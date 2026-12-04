//! `gugolpi classic`: los binarios originales incluidos, su estado y su ejecución.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
use gugolpi_classic::{ClassicRun, Request, Verification};
use gugolpi_core::classic::{self, BinaryStatus, DEFAULT_DIR, HostSupport};

use crate::cli::{ClassicArgs, ClassicTest, GlobalArgs};
use crate::debug;
use crate::exit::ExitCode;

/// Directorio de los binarios: el indicado, `third_party/classic` desde el directorio actual o
/// `classic` junto al ejecutable (como se distribuyen en un paquete).
fn resolve_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir.to_path_buf();
    }
    let from_cwd = PathBuf::from(DEFAULT_DIR);
    if from_cwd.is_dir() {
        return from_cwd;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("classic")))
        .filter(|dir| dir.is_dir())
        .unwrap_or(from_cwd)
}

/// Ejecuta el programa pedido o, sin programa, lista los originales y su estado.
pub fn run(global: &GlobalArgs, args: &ClassicArgs) -> anyhow::Result<ExitCode> {
    let dir = resolve_dir(args.dir.as_deref());
    match args.program {
        Some(program) => execute(global, args, program, &dir),
        None => list(global, &dir),
    }
}

/// Texto de una comprobación para la salida legible.
fn verdict(verification: Verification) -> &'static str {
    match verification {
        Verification::Passed => "verificado",
        Verification::Failed => "VERIFICACIÓN FALLIDA",
        Verification::Unverified => "sin verificar",
    }
}

/// Resumen de una línea de un run clásico.
fn summary(run: &ClassicRun) -> String {
    let mut parts = vec![
        format!("Clásico · {} {} · {}", run.name, run.version, run.test),
        format!("{:.3} s ({})", run.seconds, run.time_text),
    ];
    if run.program == gugolpi_classic::WPRIME {
        parts.push(format!("{} hilos", run.threads));
    }
    if let Some(checksum) = &run.checksum {
        parts.push(format!("checksum {checksum}"));
    }
    parts.push(verdict(run.verification).to_owned());
    parts.join(" · ")
}

/// Lanza un original oculto, espera su resultado y lo muestra.
fn execute(
    global: &GlobalArgs,
    args: &ClassicArgs,
    program: ClassicTest,
    dir: &Path,
) -> anyhow::Result<ExitCode> {
    let (id, default_size) = match program {
        ClassicTest::Superpi => (gugolpi_classic::SUPERPI, "1M"),
        ClassicTest::Wprime => (gugolpi_classic::WPRIME, "32M"),
    };
    let program = classic::program(id).with_context(|| format!("«{id}» no está en el catálogo"))?;
    let request = Request {
        program,
        dir,
        test: args.size.as_deref().unwrap_or(default_size),
        threads: args.threads,
        show: args.show,
        timeout: Duration::from_secs(args.timeout),
        cancel: &gugolpi_core::CancelToken::new(),
    };
    debug!(
        "modo clásico: {} · test {} · hilos {:?} · visible {} · límite {} s · binarios en {}",
        program.id,
        request.test,
        request.threads,
        request.show,
        args.timeout,
        dir.display()
    );
    let run = gugolpi_classic::run(&request, &mut |line| debug!("{line}"))?;

    if global.json {
        let doc = serde_json::json!({
            "classic": true,
            "verification": run.verification,
            "result": run,
        });
        println!("{}", serde_json::to_string_pretty(&doc)?);
    } else if !global.quiet {
        for step in &run.loops {
            let name = match step.index {
                0 => "valor inicial".to_owned(),
                index => format!("loop {index:>2}"),
            };
            println!(
                "  {name:<13}  {:>9.3} s acumulados",
                step.cumulative_seconds
            );
        }
        println!("{}", summary(&run));
        println!("{}.", run.verification_detail);
        if run.host_support == HostSupport::Emulated {
            println!("Windows en ARM lo ejecuta emulado: el tiempo no es comparable.");
        }
    }
    Ok(if run.verification == Verification::Failed {
        ExitCode::VerificationFailed
    } else {
        ExitCode::Ok
    })
}

/// Lista los originales, comprueba sus hashes y dice si esta máquina puede ejecutarlos.
fn list(global: &GlobalArgs, dir: &Path) -> anyhow::Result<ExitCode> {
    let host = HostSupport::current();
    let mut all_intact = true;
    let mut rows = Vec::new();
    debug!(
        "binarios originales en {} · soporte del host: {host:?}",
        dir.display()
    );
    for program in classic::programs() {
        let status = program.check(dir)?;
        debug!(
            "{} · {} · esperado sha256 {} · {status:?}",
            program.id,
            program.executable_path(dir).display(),
            program.sha256
        );
        all_intact &= status == BinaryStatus::Intact;
        rows.push((program, status));
    }

    if global.json {
        let programs: Vec<_> = rows
            .iter()
            .map(|(program, status)| serde_json::json!({ "program": program, "binary": status }))
            .collect();
        let doc = serde_json::json!({
            "directory": dir.display().to_string(),
            "host_support": host,
            "programs": programs,
        });
        println!("{}", serde_json::to_string_pretty(&doc)?);
    } else if !global.quiet {
        println!("Binarios originales en {}", dir.display());
        for (program, status) in &rows {
            let state = match status {
                BinaryStatus::Intact => "intacto".to_owned(),
                BinaryStatus::Missing => "NO ESTÁ".to_owned(),
                BinaryStatus::Modified { found } => format!("MODIFICADO (sha256 {found})"),
            };
            println!(
                "  {} {} · {} · {}",
                program.name,
                program.version,
                program.tests.join(", "),
                state
            );
        }
        println!(
            "{}",
            match host {
                HostSupport::Native => "Esta máquina puede ejecutarlos (Windows x86).",
                HostSupport::Emulated =>
                    "Windows en ARM los ejecuta emulados: el tiempo no es comparable.",
                HostSupport::Unsupported =>
                    "Esta máquina no puede ejecutarlos: son programas de Windows para x86.",
            }
        );
    }
    Ok(if all_intact {
        ExitCode::Ok
    } else {
        ExitCode::VerificationFailed
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_shows_the_original_time_and_what_matters_per_program() {
        let mut run = ClassicRun {
            program: gugolpi_classic::SUPERPI.to_owned(),
            name: "Super PI Mod".to_owned(),
            version: "1.5 XS".to_owned(),
            test: "1M".to_owned(),
            seconds: 9.446,
            time_text: "0h 00m 09.446s".to_owned(),
            threads: 1,
            loops: Vec::new(),
            checksum: Some("0684C916".to_owned()),
            errors: None,
            verification: Verification::Passed,
            verification_detail: String::new(),
            hidden: true,
            host_support: HostSupport::Native,
            sha256: String::new(),
            launcher_seconds: 12.0,
        };
        assert_eq!(
            summary(&run),
            "Clásico · Super PI Mod 1.5 XS · 1M · 9.446 s (0h 00m 09.446s) · checksum 0684C916 · verificado"
        );
        run.program = gugolpi_classic::WPRIME.to_owned();
        run.threads = 8;
        run.checksum = None;
        run.verification = Verification::Failed;
        assert!(summary(&run).ends_with("· 8 hilos · VERIFICACIÓN FALLIDA"));
    }
}
