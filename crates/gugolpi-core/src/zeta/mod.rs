//! Módulo Zeta: cuenta los primos hasta N con una criba de Eratóstenes segmentada.
//!
//! Es el módulo propio de GugolPi: mide enteros, caché L1/L2 y predicción de saltos, y se
//! verifica contra π(N) y la suma de primos conocidos. La criba usa rueda módulo 30 (un byte
//! representa 30 números: los 8 residuos coprimos con 2, 3 y 5) y segmentos del tamaño de la
//! caché L1 de datos.

pub mod reference;
mod sieve;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use crate::benchmark::{Benchmark, CancelToken, preflight};
use crate::config::{Module, RunConfig};
use crate::error::{Error, Result};
use crate::progress::{Progress, ProgressEvent, UNIT_NUMBERS};
use crate::result::{
    Execution, RunResult, Timing, Verification, VerificationReason, build_sealed, throughput_unit,
};
use crate::score::ZETA_CHUNK_SEGMENTS;
use crate::sysinfo::SystemInfo;
use crate::threads::{ThreadSetup, run_workers};
use crate::timeutil::now_utc_rfc3339;

pub use sieve::{SEGMENT_NUMBERS, Sieve, SieveTotals, count_primes};

/// Implementación del módulo Zeta.
#[derive(Clone, Copy, Debug, Default)]
pub struct Zeta;

/// Estadísticas de un hilo al terminar.
#[derive(Clone, Copy, Debug, Default)]
struct ThreadStats {
    seconds: f64,
    totals: SieveTotals,
}

/// Un hilo que toma bloques de segmentos de la cola dinámica hasta agotarla.
fn worker(
    sieve: &Sieve,
    next_chunk: &AtomicU64,
    done: &AtomicU64,
    progress: &Progress,
    cancel: &CancelToken,
) -> Result<ThreadStats> {
    let start = Instant::now();
    let mut totals = SieveTotals::default();
    let mut workspace = sieve.workspace();
    let chunk_numbers = ZETA_CHUNK_SEGMENTS * SEGMENT_NUMBERS;
    loop {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let index = next_chunk.fetch_add(1, Ordering::Relaxed);
        let Some(low) = index.checked_mul(chunk_numbers) else {
            break;
        };
        if low > sieve.limit() {
            break;
        }
        let high = low.saturating_add(chunk_numbers - 1).min(sieve.limit());
        totals = totals.merge(sieve.sieve_range(&mut workspace, low, high));
        let processed = high - low + 1;
        let total_done = done.fetch_add(processed, Ordering::Relaxed) + processed;
        progress.send(ProgressEvent::Advanced {
            done: total_done,
            total: sieve.limit() + 1,
        });
    }
    Ok(ThreadStats {
        seconds: start.elapsed().as_secs_f64(),
        totals,
    })
}

fn verify(totals: SieveTotals, limit: u64) -> Verification {
    let sum_hex = format!("{:016x}", totals.sum_mod_2_64);
    let mut verification = Verification::passed(Some(sum_hex.clone()));
    match reference::entry_for(limit) {
        Some(expected) => {
            let count_ok = expected.prime_count == totals.count;
            let sum_ok = expected.prime_sum_mod_2_64 == sum_hex;
            if !(count_ok && sum_ok) {
                verification.fail(
                    VerificationReason::CountMismatch,
                    u64::from(!count_ok) + u64::from(!sum_ok),
                    format!(
                        "π(N) = {} (esperado {}), suma mod 2^64 = {sum_hex} (esperada {})",
                        totals.count, expected.prime_count, expected.prime_sum_mod_2_64
                    ),
                );
            }
        }
        None => verification.unverified(format!(
            "π(N) = {}; no hay referencia embebida para este N",
            totals.count
        )),
    }
    verification
}

impl Benchmark for Zeta {
    fn module(&self) -> Module {
        Module::Zeta
    }

    fn memory_required(&self, config: &RunConfig, system: &SystemInfo) -> u64 {
        // Primos de criba hasta √N (≈ 48 B cada uno) más un segmento y sus cursores por hilo.
        let threads = config.resolve_threads(system.logical_cpus, system.physical_cores) as u64;
        let root = (config.size.value as f64).sqrt() as u64;
        let sieving_primes = root / 8 + 16;
        sieving_primes * 48 + threads * (sieving_primes * 16 + 64 * 1024) + (16 << 20)
    }

    fn run(
        &self,
        config: &RunConfig,
        system: &SystemInfo,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<RunResult> {
        preflight(self, config, system)?;
        let limit = config.size.value;
        let threads = config.resolve_threads(system.logical_cpus, system.physical_cores);
        let started_utc = now_utc_rfc3339();
        progress.send(ProgressEvent::Started {
            module: Module::Zeta,
            total: limit + 1,
            unit: UNIT_NUMBERS,
        });

        let clock = Instant::now();
        let sieve = Sieve::new(limit);
        let next_chunk = AtomicU64::new(0);
        let done = AtomicU64::new(0);
        let workers = run_workers(threads, ThreadSetup::from_config(config), |_| {
            worker(&sieve, &next_chunk, &done, progress, cancel)
        })?;
        let total_seconds = clock.elapsed().as_secs_f64();

        let totals = workers
            .outputs
            .iter()
            .fold(SieveTotals::default(), |acc, s| acc.merge(s.totals));

        progress.send(ProgressEvent::Verifying);
        let verification = verify(totals, limit);
        let timing = Timing {
            started_utc,
            total_seconds,
            loops: Vec::new(),
            per_thread_seconds: workers.outputs.iter().map(|s| s.seconds).collect(),
            throughput: if total_seconds > 0.0 {
                limit as f64 / total_seconds
            } else {
                0.0
            },
            throughput_unit: throughput_unit(Module::Zeta).to_owned(),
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
    use crate::config::{Mode, Threads};
    use crate::result::VerificationStatus;
    use std::num::NonZeroUsize;

    #[test]
    fn zeta_1g_verifies_single_and_multi() {
        let mut config = RunConfig::new(Module::Zeta, "1G").expect("size");
        let single = Zeta
            .run(
                &config,
                &SystemInfo::placeholder(),
                &Progress::none(),
                &CancelToken::new(),
            )
            .expect("run");
        assert!(single.verification.is_passed(), "{:?}", single.verification);
        assert!(single.official);

        config.mode = Mode::Multi;
        config.threads = Threads::Count(NonZeroUsize::new(3).expect("nz"));
        let multi = Zeta
            .run(
                &config,
                &SystemInfo::placeholder(),
                &Progress::none(),
                &CancelToken::new(),
            )
            .expect("run");
        assert!(multi.verification.is_passed(), "{:?}", multi.verification);
        assert_eq!(multi.verification.digest, single.verification.digest);
        assert_eq!(multi.test.threads_used, 3);
    }

    #[test]
    fn free_n_is_unverified_but_counts_right() {
        let config = RunConfig::new(Module::Zeta, "1000000").expect("size");
        let result = Zeta
            .run(
                &config,
                &SystemInfo::placeholder(),
                &Progress::none(),
                &CancelToken::new(),
            )
            .expect("run");
        assert_eq!(result.verification.status, VerificationStatus::Unverified);
        assert_eq!(
            result.verification.reason,
            Some(VerificationReason::NoReference)
        );
        assert!(!result.official);
        assert!(
            result
                .verification
                .detail
                .as_deref()
                .is_some_and(|d| d.contains("78498"))
        );
    }

    #[test]
    fn wrong_count_or_sum_fails_verification() {
        let limit = 100_000_000;
        let expected = reference::entry_for(limit).expect("ref 100M");
        let good = SieveTotals {
            count: expected.prime_count,
            sum_mod_2_64: u64::from_str_radix(&expected.prime_sum_mod_2_64, 16).expect("hex"),
        };
        assert!(verify(good, limit).is_passed());
        let v = verify(
            SieveTotals {
                count: good.count + 1,
                ..good
            },
            limit,
        );
        assert_eq!(v.status, VerificationStatus::Failed);
        assert_eq!(v.reason, Some(VerificationReason::CountMismatch));
        assert_eq!(v.errors, 1);
        let v = verify(
            SieveTotals {
                count: good.count + 1,
                sum_mod_2_64: good.sum_mod_2_64 ^ 0x10,
            },
            limit,
        );
        assert_eq!(v.errors, 2);
    }
}
