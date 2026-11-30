//! Un submódulo por subcomando y la maquinaria común de ejecución.

pub mod classic;
pub mod compare;
pub mod native;
pub mod pi;
pub mod radical;
pub mod suite;
pub mod sysinfo;
pub mod zeta;

use std::io::Write;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use gugolpi_core::suite::{Job, scaling_jobs};
use gugolpi_core::{
    Benchmark, CancelToken, Progress, ProgressEvent, RunConfig, RunResult, SystemInfo,
    benchmark_for,
};

use crate::cli::{GlobalArgs, RunArgs};
use crate::exit::ExitCode;
use crate::output;

/// Aplica las opciones comunes de ejecución a una configuración.
pub fn apply_run_args(config: &mut RunConfig, args: &RunArgs) {
    config.mode = args.mode;
    config.threads = args.threads;
    config.affinity = args.affinity;
    config.high_priority = args.high_priority;
}

/// Opciones de ejecución de un job que no forman parte de su configuración.
#[derive(Clone, Copy, Debug, Default)]
pub struct JobOptions {
    /// Repeticiones medidas.
    pub repeat: u32,
    /// Un run previo sin medir.
    pub warmup: bool,
}

/// Ejecuta un job `repeat` veces con progreso y resúmenes según las opciones globales.
pub fn run_job(
    global: &GlobalArgs,
    benchmark: &dyn Benchmark,
    job: &Job,
    options: JobOptions,
    system: &SystemInfo,
) -> anyhow::Result<Vec<RunResult>> {
    let cancel = CancelToken::new();
    let repeat = options.repeat.max(1);
    let mut results = Vec::with_capacity(repeat as usize);
    let verbose = !global.quiet && !global.json;

    if options.warmup {
        if verbose {
            eprintln!("Calentando con {} (no se mide)…", job.label);
        }
        benchmark
            .run(&job.config, system, &Progress::none(), &cancel)
            .with_context(|| format!("{} no pudo completarse en el calentamiento", job.label))?;
    }

    for iteration in 1..=repeat {
        if verbose {
            let suffix = if repeat > 1 {
                format!(" (run {iteration}/{repeat})")
            } else {
                String::new()
            };
            eprintln!("Ejecutando {}{suffix}…", job.label);
        }
        let (progress, receiver) = Progress::channel();
        let progress = if verbose { progress } else { Progress::none() };
        let reporter = verbose.then(|| thread::spawn(move || report_progress(&receiver)));

        let result = benchmark.run(&job.config, system, &progress, &cancel);
        drop(progress);
        if let Some(handle) = reporter {
            let _ = handle.join();
        }
        let result = result.with_context(|| format!("{} no pudo completarse", job.label))?;

        if let Some(dir) = &global.out {
            let path = output::write_result(dir, &result)?;
            if verbose {
                eprintln!("Resultado guardado en {}", path.display());
            }
        }
        if verbose {
            output::print_summary(&result);
        }
        results.push(result);
    }
    if verbose {
        output::print_repeat_summary(&results);
    }
    Ok(results)
}

/// Punto común de los comandos `pi`, `radical` y `zeta`: barrido de escalado o run normal.
pub fn execute(global: &GlobalArgs, config: RunConfig, args: &RunArgs) -> anyhow::Result<ExitCode> {
    let benchmark = benchmark_for(config.module)?;
    let system = SystemInfo::collect();
    let jobs = if args.scaling {
        scaling_jobs(&config, &system)
    } else {
        vec![Job::from_config(config)]
    };

    let mut all = Vec::new();
    for job in &jobs {
        let options = JobOptions {
            repeat: args.repeat,
            warmup: args.warmup,
        };
        let results = run_job(global, benchmark.as_ref(), job, options, &system)?;
        all.push((job.clone(), results));
    }

    if global.json {
        let flat: Vec<RunResult> = all.iter().flat_map(|(_, r)| r.iter().cloned()).collect();
        output::print_json(&flat)?;
    } else if args.scaling && !global.quiet {
        output::print_scaling_table(&all);
    }
    Ok(exit_code_for(all.iter().flat_map(|(_, r)| r.iter())))
}

/// Código de salida a partir de los resultados: 2 si alguna verificación falló.
pub fn exit_code_for<'a>(results: impl Iterator<Item = &'a RunResult>) -> ExitCode {
    let mut any_failed = false;
    for r in results {
        any_failed |= r.verification.status == gugolpi_core::VerificationStatus::Failed;
    }
    if any_failed {
        ExitCode::VerificationFailed
    } else {
        ExitCode::Ok
    }
}

/// Muestra el progreso por stderr, sin inundar: como mucho una actualización cada 200 ms.
fn report_progress(receiver: &Receiver<ProgressEvent>) {
    let mut stderr = std::io::stderr().lock();
    let mut last_print: Option<Instant> = None;
    let mut line_open = false;
    for event in receiver {
        match event {
            ProgressEvent::Advanced { done, total } => {
                let due = last_print.is_none_or(|t| t.elapsed() >= Duration::from_millis(200));
                if due || done == total {
                    let pct = if total > 0 {
                        done as f64 / total as f64 * 100.0
                    } else {
                        0.0
                    };
                    let _ = write!(stderr, "\r  progreso {pct:5.1} %");
                    let _ = stderr.flush();
                    last_print = Some(Instant::now());
                    line_open = true;
                }
            }
            ProgressEvent::Loop {
                index,
                seconds,
                cumulative_seconds,
            } => {
                if line_open {
                    let _ = writeln!(stderr);
                    line_open = false;
                }
                let _ = writeln!(
                    stderr,
                    "  Loop {index:>2}: {seconds:>9.3} s  (acumulado {cumulative_seconds:>9.3} s)"
                );
            }
            ProgressEvent::Verifying | ProgressEvent::Finished if line_open => {
                let _ = writeln!(stderr);
                line_open = false;
            }
            _ => {}
        }
    }
    if line_open {
        let _ = writeln!(stderr);
    }
}
