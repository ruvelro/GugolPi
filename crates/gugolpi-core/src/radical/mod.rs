//! Módulo Radical: raíces cuadradas de 1..N por Newton–Raphson, como wPrime.
//!
//! El algoritmo por número `k` replica la descripción oficial de wPrime:
//!
//! 1. arrancar en `x = k / 2`;
//! 2. iterar `x ← x − (x² − k) / (2x)` hasta que el signo de `(x² − k) / (2x)` cambie
//!    respecto a la iteración anterior (o sea exactamente cero);
//! 3. aplicar [`RADICAL_REFINE_ITERATIONS`] iteraciones más;
//! 4. verificar `|x² − k| ≤ k · 2^RADICAL_TOLERANCE_EXPONENT`.
//!
//! Todo en `f64` y sin la instrucción `sqrt`: la carga es la cadena de divisiones y
//! multiplicaciones de Newton. Además del cotejo valor a valor, el checksum de todas las raíces
//! se compara con una referencia embebida en los tamaños listados ([`reference`]).

mod newton;
pub mod reference;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::benchmark::{Benchmark, CancelToken, preflight};
use crate::config::{Module, RunConfig};
use crate::error::{Error, Result};
use crate::progress::{Progress, ProgressEvent, UNIT_NUMBERS};
use crate::result::{
    Execution, RunResult, Timing, Verification, VerificationReason, build_sealed, throughput_unit,
};
use crate::score::RADICAL_CHUNK;
use crate::sysinfo::SystemInfo;
use crate::threads::{ThreadSetup, run_workers};
use crate::timeutil::now_utc_rfc3339;

pub use newton::newton_sqrt;

/// Implementación del módulo Radical.
#[derive(Clone, Copy, Debug, Default)]
pub struct Radical;

/// Estadísticas de un hilo al terminar su parte.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct ThreadStats {
    seconds: f64,
    numbers: u64,
    errors: u64,
    checksum: u64,
}

impl ThreadStats {
    fn merge(self, other: Self) -> Self {
        Self {
            seconds: self.seconds.max(other.seconds),
            numbers: self.numbers + other.numbers,
            errors: self.errors + other.errors,
            checksum: self.checksum.wrapping_add(other.checksum),
        }
    }
}

/// Procesa el rango cerrado `[first, last]` y devuelve errores y checksum.
///
/// El checksum es la suma módulo 2^64 de la representación en bits de cada raíz: es
/// independiente del orden y del reparto entre hilos, así que dos runs correctos del mismo
/// tamaño dan el mismo valor en cualquier máquina.
fn process_range(first: u64, last: u64) -> (u64, u64) {
    let mut errors = 0_u64;
    let mut checksum = 0_u64;
    for k in first..=last {
        let (root, ok) = newton::sqrt_and_check(std::hint::black_box(k as f64));
        errors += u64::from(!ok);
        checksum = checksum.wrapping_add(root.to_bits());
    }
    (errors, checksum)
}

/// Divide `[1, n]` en bloques de [`RADICAL_CHUNK`] y devuelve el rango del bloque `index`.
fn chunk_range(n: u64, index: u64) -> Option<(u64, u64)> {
    let first = index.checked_mul(RADICAL_CHUNK)?.checked_add(1)?;
    if first > n {
        return None;
    }
    let last = first.saturating_add(RADICAL_CHUNK - 1).min(n);
    Some((first, last))
}

#[cfg(test)]
fn chunk_count(n: u64) -> u64 {
    n.div_ceil(RADICAL_CHUNK)
}

/// Un hilo que toma bloques de la cola dinámica hasta agotarla.
fn dynamic_worker(
    n: u64,
    next_chunk: &AtomicU64,
    done: &AtomicU64,
    progress: &Progress,
    cancel: &CancelToken,
) -> Result<ThreadStats> {
    let start = Instant::now();
    let mut stats = ThreadStats::default();
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let index = next_chunk.fetch_add(1, Ordering::Relaxed);
        let Some((first, last)) = chunk_range(n, index) else {
            break;
        };
        let (errors, checksum) = process_range(first, last);
        let count = last - first + 1;
        stats.numbers += count;
        stats.errors += errors;
        stats.checksum = stats.checksum.wrapping_add(checksum);
        let total_done = done.fetch_add(count, Ordering::Relaxed) + count;
        progress.send(ProgressEvent::Advanced {
            done: total_done,
            total: n,
        });
    }
    stats.seconds = start.elapsed().as_secs_f64();
    Ok(stats)
}

/// Un hilo con un rango contiguo fijo (reparto estático).
fn static_worker(
    first: u64,
    last: u64,
    n: u64,
    done: &AtomicU64,
    progress: &Progress,
    cancel: &CancelToken,
) -> Result<ThreadStats> {
    let start = Instant::now();
    let mut stats = ThreadStats::default();
    let mut lo = first;
    while lo <= last {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let hi = lo.saturating_add(RADICAL_CHUNK - 1).min(last);
        let (errors, checksum) = process_range(lo, hi);
        let count = hi - lo + 1;
        stats.numbers += count;
        stats.errors += errors;
        stats.checksum = stats.checksum.wrapping_add(checksum);
        let total_done = done.fetch_add(count, Ordering::Relaxed) + count;
        progress.send(ProgressEvent::Advanced {
            done: total_done,
            total: n,
        });
        lo = hi + 1;
    }
    stats.seconds = start.elapsed().as_secs_f64();
    Ok(stats)
}

/// Rango contiguo del hilo `i` de `threads` sobre `[1, n]`.
fn static_range(n: u64, i: usize, threads: usize) -> (u64, u64) {
    let threads = threads as u64;
    let i = i as u64;
    let first = n * i / threads + 1;
    let last = n * (i + 1) / threads;
    (first, last)
}

/// Verificación de un run: rango completo, cero errores de tolerancia y, si hay referencia,
/// checksum idéntico.
fn verify(merged: ThreadStats, n: u64) -> Verification {
    let checksum = format!("{:016x}", merged.checksum);
    let mut verification = Verification::passed(Some(checksum.clone()));
    if merged.numbers != n {
        verification.fail(
            VerificationReason::IncompleteRange,
            n.abs_diff(merged.numbers),
            format!("se procesaron {} números de {n}", merged.numbers),
        );
    } else if merged.errors > 0 {
        verification.fail(
            VerificationReason::ToleranceErrors,
            merged.errors,
            format!(
                "{} raíces no cumplen x² = k dentro de la tolerancia",
                merged.errors
            ),
        );
    }
    match reference::checksum_for(n) {
        Some(expected) if expected != checksum => verification.fail(
            VerificationReason::ChecksumMismatch,
            1,
            format!("checksum {checksum} distinto de la referencia {expected}"),
        ),
        Some(_) => {}
        None => {
            // Sin referencia el run sigue verificado valor a valor (x² = k); sólo se anota.
            if verification.is_passed() {
                verification.detail = Some(
                    "sin checksum de referencia para este N; verificado por x² = k".to_owned(),
                );
            }
        }
    }
    verification
}

impl Benchmark for Radical {
    fn module(&self) -> Module {
        Module::Radical
    }

    fn memory_required(&self, _config: &RunConfig, _system: &SystemInfo) -> u64 {
        // Sólo pilas de hilo y contadores: despreciable.
        16 << 20
    }

    fn run(
        &self,
        config: &RunConfig,
        system: &SystemInfo,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<RunResult> {
        preflight(self, config, system)?;
        let n = config.size.value;
        let threads = config.resolve_threads(system.logical_cpus, system.physical_cores);
        let static_split = config.radical.static_split;

        let started_utc = now_utc_rfc3339();
        progress.send(ProgressEvent::Started {
            module: Module::Radical,
            total: n,
            unit: UNIT_NUMBERS,
        });

        let next_chunk = AtomicU64::new(0);
        let done = AtomicU64::new(0);
        let clock = Instant::now();
        let workers = run_workers(threads, ThreadSetup::from_config(config), |index| {
            if static_split {
                let (first, last) = static_range(n, index, threads);
                static_worker(first, last, n, &done, progress, cancel)
            } else {
                dynamic_worker(n, &next_chunk, &done, progress, cancel)
            }
        })?;
        let total_seconds = clock.elapsed().as_secs_f64();

        let merged = workers
            .outputs
            .iter()
            .copied()
            .fold(ThreadStats::default(), ThreadStats::merge);

        progress.send(ProgressEvent::Verifying);
        let verification = verify(merged, n);
        let timing = Timing {
            started_utc,
            total_seconds,
            loops: Vec::new(),
            per_thread_seconds: workers.outputs.iter().map(|s| s.seconds).collect(),
            throughput: if total_seconds > 0.0 {
                n as f64 / total_seconds
            } else {
                0.0
            },
            throughput_unit: throughput_unit(Module::Radical).to_owned(),
        };
        progress.send(ProgressEvent::Finished);
        Ok(build_sealed(
            config,
            system,
            Execution {
                threads_used: threads,
                affinity_applied: workers.affinity_applied,
                priority_applied: workers.priority_applied,
            },
            timing,
            verification,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Mode, RadicalOptions, Threads};
    use crate::result::VerificationStatus;
    use std::num::NonZeroUsize;

    fn run(n: &str, mode: Mode, static_split: bool) -> RunResult {
        let mut config = RunConfig::new(Module::Radical, n).expect("size");
        config.mode = mode;
        config.threads = Threads::Count(NonZeroUsize::new(3).expect("nonzero"));
        config.radical = RadicalOptions { static_split };
        Radical
            .run(
                &config,
                &SystemInfo::placeholder(),
                &Progress::none(),
                &CancelToken::new(),
            )
            .expect("run")
    }

    #[test]
    fn chunking_covers_the_whole_range() {
        let n = 2_500_001;
        let mut covered = 0;
        let mut index = 0;
        while let Some((first, last)) = chunk_range(n, index) {
            covered += last - first + 1;
            index += 1;
        }
        assert_eq!(covered, n);
        assert_eq!(index, chunk_count(n));
        assert!(chunk_range(n, index).is_none());
    }

    #[test]
    fn static_ranges_partition_without_gaps() {
        let n = 10_000_007;
        let threads = 7;
        let mut expected_first = 1;
        for i in 0..threads {
            let (first, last) = static_range(n, i, threads);
            assert_eq!(first, expected_first);
            expected_first = last + 1;
        }
        assert_eq!(expected_first, n + 1);
    }

    #[test]
    fn single_and_multi_give_identical_checksums() {
        let single = run("3000000", Mode::Single, false);
        let dynamic = run("3000000", Mode::Multi, false);
        let fixed = run("3000000", Mode::Multi, true);
        assert!(single.verification.is_passed());
        assert_eq!(single.test.threads_used, 1);
        assert_eq!(dynamic.test.threads_used, 3);
        assert_eq!(single.verification.digest, dynamic.verification.digest);
        assert_eq!(single.verification.digest, fixed.verification.digest);
        assert!(single.integrity_ok());
        assert!(!single.official, "un N libre no puntúa");
        assert!(!fixed.test.config.is_official());
        assert!(single.verification.reason.is_none());
    }

    #[test]
    fn verify_flags_each_failure_kind() {
        let n = 32_000_000;
        let expected = reference::checksum_for(n).expect("referencia 32M");
        let good = ThreadStats {
            seconds: 1.0,
            numbers: n,
            errors: 0,
            checksum: u64::from_str_radix(expected, 16).expect("hex"),
        };
        assert!(verify(good, n).is_passed());

        let short = ThreadStats {
            numbers: n - 5,
            ..good
        };
        let v = verify(short, n);
        assert_eq!(v.status, VerificationStatus::Failed);
        assert_eq!(v.reason, Some(VerificationReason::IncompleteRange));
        assert_eq!(v.errors, 5);

        let tolerance = ThreadStats { errors: 2, ..good };
        let v = verify(tolerance, n);
        assert_eq!(v.reason, Some(VerificationReason::ToleranceErrors));
        assert_eq!(v.errors, 2);

        let silent = ThreadStats {
            checksum: good.checksum ^ 1,
            ..good
        };
        let v = verify(silent, n);
        assert_eq!(v.status, VerificationStatus::Failed);
        assert_eq!(v.reason, Some(VerificationReason::ChecksumMismatch));
        assert!(!v.is_passed());
    }

    #[test]
    fn cancellation_is_reported() {
        let config = RunConfig::new(Module::Radical, "32M").expect("size");
        let cancel = CancelToken::new();
        cancel.cancel();
        let err = Radical
            .run(
                &config,
                &SystemInfo::placeholder(),
                &Progress::none(),
                &cancel,
            )
            .expect_err("debe cancelar");
        assert!(matches!(err, Error::Cancelled));
    }

    #[test]
    fn wrong_module_is_rejected() {
        let config = RunConfig::new(Module::Zeta, "100M").expect("size");
        let err = Radical
            .run(
                &config,
                &SystemInfo::placeholder(),
                &Progress::none(),
                &CancelToken::new(),
            )
            .expect_err("módulo incorrecto");
        assert!(matches!(err, Error::InvalidConfig(_)));
    }
}
