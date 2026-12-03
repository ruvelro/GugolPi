//! `xtask`: tareas de desarrollo de GugolPi.
//!
//! - `cargo xtask audit`: lo comprueba, compila y ejecuta todo y deja un `.tar.gz` con los
//!   resultados y las trazas, para depurar en otra máquina.
//! - `cargo xtask build-native`: compila `native/` sin `make` (el camino para Windows).

#![allow(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

mod audit;
mod native_build;
mod report;
mod runner;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
uso: cargo xtask audit [--quick] [--gui] [--probe-classic] [--verbose] [--out DIR]
     cargo xtask build-native

audit          Formato, clippy, tests, compilación y todos los benchmarks con trazas de
               depuración. Deja audit-results/gugolpi-audit-<so>-<arch>-<fecha>.tar.gz.
  --quick          Sólo los tamaños pequeños (un par de minutos).
  --gui            Incluye la GUI de Tauri en clippy y tests.
  --probe-classic  En Windows, abre Super PI y wPrime originales y vuelca su ventana.
  --verbose        Repite en pantalla la traza de audit.log.
  --out DIR        Directorio de resultados (por defecto, audit-results).
build-native   Compila native/build/gugolpi-native con el compilador del sistema.";

/// Raíz del repositorio: el directorio que contiene a `xtask/`.
fn repo_root() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap_or(manifest).to_path_buf()
}

/// Interpreta las opciones de `audit`; `None` si alguna no se entiende.
fn audit_options(args: &[String]) -> Option<audit::Options> {
    let mut options = audit::Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--quick" => options.quick = true,
            "--gui" => options.gui = true,
            "--probe-classic" => options.probe_classic = true,
            "--verbose" => options.verbose = true,
            "--out" => options.out = Some(PathBuf::from(args.next()?)),
            _ => return None,
        }
    }
    Some(options)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = repo_root();
    let result = match args.split_first() {
        Some((task, rest)) if task == "audit" => {
            let Some(options) = audit_options(rest) else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            audit::run(&root, &options)
        }
        Some((task, [])) if task == "build-native" => native_build::build(&root).map(|()| true),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn audit_options_are_parsed() {
        let args = ["--quick", "--out", "x"].map(str::to_owned);
        let options = audit_options(&args).expect("opciones válidas");
        assert!(options.quick && !options.gui);
        assert_eq!(options.out, Some(PathBuf::from("x")));
        assert!(audit_options(&["--nope".to_owned()]).is_none());
        assert!(audit_options(&["--out".to_owned()]).is_none());
    }

    #[test]
    fn utc_stamp_matches_known_dates() {
        let at = |secs| report::utc_stamp(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0).iso, "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400).iso, "2000-02-29T00:00:00Z");
        assert_eq!(at(1_796_058_896).compact, "20261130T171456Z");
    }

    #[test]
    fn benchmark_figures_are_read_from_both_json_shapes() {
        let official = r#"{"timing":{"total_seconds":1.5,"loops":[{},{}]},
            "test":{"threads_used":4},"verification":{"status":"passed"}}"#;
        let b = report::Benchmark::from_output("Pi", "gugolpi", runner::Status::Passed, official);
        assert_eq!(
            (b.seconds, b.threads, b.loops),
            (Some(1.5), Some(4), Some(2))
        );
        assert_eq!(b.verification.as_deref(), Some("passed"));

        let native = r#"{"experimental":true,"verification":"failed",
            "result":{"seconds":0.25,"threads":10}}"#;
        let b = report::Benchmark::from_output("wPrime", "nativo", runner::Status::Failed, native);
        assert_eq!(
            (b.seconds, b.threads, b.loops),
            (Some(0.25), Some(10), None)
        );
        assert_eq!(b.verification.as_deref(), Some("failed"));

        let classic = r#"{"classic":true,"verification":"passed",
            "result":{"seconds":9.446,"threads":1,"loops":[
            {"index":17,"cumulative_seconds":8.1},{"index":18,"cumulative_seconds":8.6},
            {"index":19,"cumulative_seconds":9.0}]}}"#;
        let b =
            report::Benchmark::from_output("Super PI", "clásico", runner::Status::Passed, classic);
        assert_eq!(
            (b.seconds, b.threads, b.loops),
            (Some(9.446), Some(1), Some(19))
        );
        assert_eq!(b.verification.as_deref(), Some("passed"));

        let broken = report::Benchmark::from_output("x", "nativo", runner::Status::Failed, "");
        assert!(broken.seconds.is_none() && broken.verification.is_none());
    }
}
