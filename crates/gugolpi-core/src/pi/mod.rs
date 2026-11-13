//! Módulo Pi: dígitos decimales de Pi por Gauss–Legendre con multiplicación FFT, como SuperPi.
//!
//! El comportamiento por defecto es el de SuperPi: un hilo, tamaños clásicos (16K–32M) e informe
//! del tiempo de cada loop. El modo multi lanza instancias independientes del mismo cálculo, una
//! por hilo (el "SuperPi ×N" de los overclockers).

mod agm;
pub mod reference;

use std::time::Instant;

use crate::benchmark::{Benchmark, CancelToken, preflight};
use crate::config::{Module, RunConfig};
use crate::error::{Error, Result};
use crate::progress::{Progress, ProgressEvent, UNIT_DIGITS};
use crate::result::{
    Execution, RunResult, Timing, Verification, VerificationReason, build_sealed, sha256_hex,
    throughput_unit,
};
use crate::score::{FFT_ROUNDING_LIMIT, PI_GUARD_LIMBS};
use crate::sysinfo::SystemInfo;
use crate::threads::{ThreadSetup, Workers, run_workers};
use crate::timeutil::now_utc_rfc3339;

pub use agm::{PiComputation, compute};

/// Implementación del módulo Pi.
#[derive(Clone, Copy, Debug, Default)]
pub struct Pi;

/// Memoria estimada de una instancia para `digits` decimales.
///
/// Búfer complejo (16 B/punto) y tabla de twiddles (8 B/punto, la mitad de los puntos) más los
/// números de trabajo del AGM y de Newton, calibrado con el RSS medido.
pub fn memory_per_instance(digits: u64) -> u64 {
    let limbs = digits / 4 + 1 + PI_GUARD_LIMBS as u64;
    let fft_points = (2 * limbs).next_power_of_two();
    fft_points * 24 + limbs * 100
}

/// Lanza `instances` cálculos independientes y devuelve lo que calcularon y el tiempo total de
/// pared desde el arranque del primero hasta el final del último. Los dígitos siguen en punto
/// fijo: nada de lo que tarda en convertirlos entra en el tiempo.
fn run_instances(
    digits: u64,
    instances: usize,
    setup: ThreadSetup,
    progress: &Progress,
    cancel: &CancelToken,
) -> Result<(Workers<PiComputation>, f64)> {
    let clock = Instant::now();
    let workers = run_workers(instances, setup, |index| {
        // Sólo la primera instancia informa de sus loops, para no entremezclar.
        let silent = Progress::none();
        let reporter = if index == 0 { progress } else { &silent };
        compute(digits, reporter, cancel)
    })?;
    Ok((workers, clock.elapsed().as_secs_f64()))
}

/// Coteja los hashes de todas las instancias con la referencia y el error de la FFT con su
/// límite.
fn verify(digests: &[String], max_fft_error: f64, digits: u64) -> Verification {
    let mut verification = Verification::passed(digests.first().cloned());
    verification.max_fft_error = Some(max_fft_error);
    match reference::sha256_for(digits) {
        Some(expected) => {
            let mismatches = digests.iter().filter(|d| d.as_str() != expected).count() as u64;
            if mismatches > 0 {
                verification.fail(
                    VerificationReason::DigestMismatch,
                    mismatches,
                    format!(
                        "{mismatches} de {} instancias no coinciden con los dígitos de referencia",
                        digests.len()
                    ),
                );
            }
        }
        None => verification
            .unverified("no hay dígitos de referencia embebidos para este tamaño".to_owned()),
    }
    if max_fft_error > FFT_ROUNDING_LIMIT {
        verification.fail(
            VerificationReason::FftRounding,
            1,
            format!(
                "error de redondeo de la FFT {max_fft_error:.3} > {FFT_ROUNDING_LIMIT} (CPU inestable)"
            ),
        );
    }
    verification
}

/// Guarda los dígitos de la primera instancia si se pidió (fuera del tiempo medido).
fn save_digits(config: &RunConfig, decimals: Option<&str>) -> Result<()> {
    if let Some(path) = &config.pi.save_digits
        && let Some(decimals) = decimals
    {
        let text = format!("3.{decimals}\n");
        std::fs::write(path, text).map_err(|source| Error::Io {
            path: path.display().to_string(),
            source,
        })?;
    }
    Ok(())
}

impl Benchmark for Pi {
    fn module(&self) -> Module {
        Module::Pi
    }

    fn memory_required(&self, config: &RunConfig, system: &SystemInfo) -> u64 {
        let instances = config.resolve_threads(system.logical_cpus, system.physical_cores) as u64;
        memory_per_instance(config.size.value) * instances
    }

    fn run(
        &self,
        config: &RunConfig,
        system: &SystemInfo,
        progress: &Progress,
        cancel: &CancelToken,
    ) -> Result<RunResult> {
        preflight(self, config, system)?;
        let digits = config.size.value;
        let instances = config.resolve_threads(system.logical_cpus, system.physical_cores);
        let started_utc = now_utc_rfc3339();
        progress.send(ProgressEvent::Started {
            module: Module::Pi,
            total: digits,
            unit: UNIT_DIGITS,
        });

        let (workers, total_seconds) = run_instances(
            digits,
            instances,
            ThreadSetup::from_config(config),
            progress,
            cancel,
        )?;
        progress.send(ProgressEvent::Verifying);

        // A partir de aquí el cronómetro está parado: conversión a texto, hash y fichero.
        let mut first_decimals = None;
        let mut digests = Vec::with_capacity(instances);
        for (index, computation) in workers.outputs.iter().enumerate() {
            let decimals = computation.decimals();
            digests.push(sha256_hex(decimals.as_bytes()));
            if index == 0 && config.pi.save_digits.is_some() {
                first_decimals = Some(decimals);
            }
        }
        let max_fft_error = workers
            .outputs
            .iter()
            .map(|c| c.max_fft_error)
            .fold(0.0, f64::max);
        let verification = verify(&digests, max_fft_error, digits);
        save_digits(config, first_decimals.as_deref())?;

        let timing = Timing {
            started_utc,
            total_seconds,
            loops: workers
                .outputs
                .first()
                .map(|c| c.loops.clone())
                .unwrap_or_default(),
            per_thread_seconds: workers.outputs.iter().map(|c| c.compute_seconds).collect(),
            throughput: if total_seconds > 0.0 {
                digits as f64 * instances as f64 / total_seconds
            } else {
                0.0
            },
            throughput_unit: throughput_unit(Module::Pi).to_owned(),
        };
        progress.send(ProgressEvent::Finished);
        Ok(build_sealed(
            config,
            system,
            Execution {
                threads_used: instances,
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
    use crate::config::Mode;
    use crate::result::VerificationStatus;

    fn run(config: &RunConfig, system: &SystemInfo) -> Result<RunResult> {
        Pi.run(config, system, &Progress::none(), &CancelToken::new())
    }

    #[test]
    fn pi_16k_single_matches_reference() {
        let config = RunConfig::new(Module::Pi, "16K").expect("size");
        let result = run(&config, &SystemInfo::placeholder()).expect("run");
        assert!(result.verification.is_passed(), "{:?}", result.verification);
        assert_eq!(result.timing.loops.len(), 13);
        assert!(result.official);
        assert!(result.integrity_ok());
        assert!(!result.test.affinity_applied);
        assert_eq!(result.timing.per_thread_seconds.len(), 1);
    }

    #[test]
    fn pi_multi_instances_all_verify() {
        let mut config = RunConfig::new(Module::Pi, "16K").expect("size");
        config.mode = Mode::Multi;
        config.threads = crate::config::Threads::Count(std::num::NonZeroUsize::new(2).expect("nz"));
        let result = run(&config, &SystemInfo::placeholder()).expect("run");
        assert!(result.verification.is_passed());
        assert_eq!(result.test.threads_used, 2);
        assert_eq!(result.timing.per_thread_seconds.len(), 2);
    }

    #[test]
    fn insufficient_memory_is_rejected_before_computing() {
        let config = RunConfig::new(Module::Pi, "32M").expect("size");
        let mut system = SystemInfo::placeholder();
        system.available_memory_bytes = 64 << 20;
        let err = run(&config, &system).expect_err("sin memoria");
        assert!(matches!(err, Error::InsufficientMemory { .. }));
    }

    #[test]
    fn digest_mismatch_fails_verification() {
        let digits = 16_384;
        let good = reference::sha256_for(digits).expect("ref").to_owned();
        let bad = "0".repeat(64);
        let v = verify(&[good.clone(), bad], 1e-4, digits);
        assert_eq!(v.status, VerificationStatus::Failed);
        assert_eq!(v.reason, Some(VerificationReason::DigestMismatch));
        assert_eq!(v.errors, 1);
        let v = verify(&[good], 1e-4, digits);
        assert!(v.is_passed());
    }

    #[test]
    fn fft_rounding_over_the_limit_fails_even_with_right_digits() {
        let digits = 16_384;
        let good = reference::sha256_for(digits).expect("ref").to_owned();
        let v = verify(&[good], FFT_ROUNDING_LIMIT + 0.01, digits);
        assert_eq!(v.status, VerificationStatus::Failed);
        assert_eq!(v.reason, Some(VerificationReason::FftRounding));
    }

    #[test]
    fn unknown_size_is_unverified_not_failed() {
        let v = verify(&["abc".to_owned()], 1e-4, 12_345);
        assert_eq!(v.status, VerificationStatus::Unverified);
        assert_eq!(v.reason, Some(VerificationReason::NoReference));
    }

    /// Test dorado de la cifra insignia; tarda unos segundos en release y bastante más en debug,
    /// por eso va ignorado y lo ejecuta la CI nocturna con `--ignored`.
    #[test]
    #[ignore = "lento: Pi 1M completo"]
    fn pi_1m_matches_reference() {
        let config = RunConfig::new(Module::Pi, "1M").expect("size");
        let result = run(&config, &SystemInfo::placeholder()).expect("run");
        assert!(result.verification.is_passed(), "{:?}", result.verification);
        assert_eq!(result.timing.loops.len(), 19);
        assert!(result.official);
    }
}
