//! `gugolpi classic`: los binarios originales incluidos y su estado.

use std::path::{Path, PathBuf};

use gugolpi_core::classic::{self, BinaryStatus, DEFAULT_DIR, HostSupport};

use crate::cli::{ClassicArgs, GlobalArgs};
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

/// Lista los originales, comprueba sus hashes y dice si esta máquina puede ejecutarlos.
pub fn run(global: &GlobalArgs, args: &ClassicArgs) -> anyhow::Result<ExitCode> {
    let dir = resolve_dir(args.dir.as_deref());
    let host = HostSupport::current();
    let mut all_intact = true;
    let mut rows = Vec::new();
    debug!(
        "binarios originales en {} · soporte del host: {host:?}",
        dir.display()
    );
    for program in classic::programs() {
        let status = program.check(&dir)?;
        debug!(
            "{} · {} · esperado sha256 {} · {status:?}",
            program.id,
            program.executable_path(&dir).display(),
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
