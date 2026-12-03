//! Resumen de la auditoría (`summary.json`, `summary.md`) y empaquetado de los resultados.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use serde_json::{Value, json};

use crate::runner::{Kind, Outcome, Runner, Status, human};

/// Versión del formato de `summary.json`.
const SUMMARY_VERSION: u32 = 1;

/// Líneas del final de stderr que se copian al resumen de un paso fallido.
const TAIL_LINES: usize = 40;

/// Un instante en UTC, en los dos formatos que usa la auditoría.
pub struct Stamp {
    /// `20261130T171456Z`, para nombres de fichero.
    pub compact: String,
    /// `2026-11-30T17:14:56Z`.
    pub iso: String,
}

/// Convierte un instante a fecha y hora UTC (calendario gregoriano, algoritmo de días civiles
/// de H. Hinnant) sin depender de una biblioteca de fechas.
pub fn utc_stamp(time: SystemTime) -> Stamp {
    let secs = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (clock, days) = (secs % 86_400, secs / 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (h, m, s) = (clock / 3_600, clock % 3_600 / 60, clock % 60);
    Stamp {
        compact: format!("{year:04}{month:02}{day:02}T{h:02}{m:02}{s:02}Z"),
        iso: format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z"),
    }
}

/// Cifras de un benchmark, sacadas del JSON que imprime la CLI.
pub struct Benchmark {
    /// Test y tamaño («Pi 1M»).
    pub label: String,
    /// `gugolpi` (módulos oficiales), `nativo` (núcleos experimentales) o `clásico` (binarios
    /// originales).
    pub engine: &'static str,
    /// Cómo acabó el proceso.
    pub status: Status,
    /// Tiempo medido por el propio benchmark.
    pub seconds: Option<f64>,
    /// Hilos usados.
    pub threads: Option<u64>,
    /// Iteraciones del AGM, en los tests de Pi.
    pub loops: Option<usize>,
    /// Resultado de la verificación matemática (`passed`, `failed`…).
    pub verification: Option<String>,
}

impl Benchmark {
    /// Interpreta la salida `--json` de un módulo oficial, de `gugolpi native` o de
    /// `gugolpi classic`.
    pub fn from_output(label: &str, engine: &'static str, status: Status, stdout: &str) -> Self {
        let doc: Value = serde_json::from_str(stdout).unwrap_or(Value::Null);
        // Las iteraciones del modo clásico van numeradas y pueden no estar todas (Super PI sólo
        // conserva las últimas, y el valor inicial es la 0): cuenta la última, no las que hay.
        let loops = |value: &Value| {
            let steps = value.as_array()?;
            let last = steps.iter().filter_map(|step| step["index"].as_u64()).max();
            last.and_then(|index| usize::try_from(index).ok())
                .or(Some(steps.len()))
                .filter(|&n| n > 0)
        };
        // El modo nativo y el clásico comparten forma; los módulos oficiales dan un RunResult.
        let wrapped = doc.get("experimental").is_some() || doc.get("classic").is_some();
        let (seconds, threads, loop_count, verification) = if wrapped {
            (
                doc["result"]["seconds"].as_f64(),
                doc["result"]["threads"].as_u64(),
                loops(&doc["result"]["loops"]),
                doc["verification"].as_str(),
            )
        } else {
            (
                doc["timing"]["total_seconds"].as_f64(),
                doc["test"]["threads_used"].as_u64(),
                loops(&doc["timing"]["loops"]),
                doc["verification"]["status"].as_str(),
            )
        };
        Self {
            label: label.to_owned(),
            engine,
            status,
            seconds,
            threads,
            loops: loop_count,
            verification: verification.map(str::to_owned),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "label": self.label,
            "engine": self.engine,
            "status": self.status.name(),
            "seconds": self.seconds,
            "threads": self.threads,
            "loops": self.loops,
            "verification": self.verification,
        })
    }
}

fn outcome_json(outcome: &Outcome) -> Value {
    json!({
        "index": outcome.index,
        "id": outcome.id,
        "title": outcome.title,
        "kind": outcome.kind.name(),
        "command": outcome.command,
        "status": outcome.status.name(),
        "exit_code": outcome.exit_code,
        "seconds": outcome.seconds,
        "stdout": outcome.stdout,
        "stderr": outcome.stderr,
        "note": outcome.note,
    })
}

/// Primera línea no vacía de la salida de un paso informativo.
fn first_line(runner: &Runner, id: &str) -> Option<String> {
    let index = runner
        .outcomes
        .iter()
        .position(|outcome| outcome.id == id)?;
    let text = runner.stdout_of(index)?;
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

/// Últimas líneas de un fichero de log.
fn tail(runner: &Runner, name: Option<&String>) -> String {
    let text = name
        .and_then(|name| std::fs::read(runner.dir().join(name)).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(TAIL_LINES)..].join("\n")
}

fn optional<T: std::fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "—".to_owned(), |v| v.to_string())
}

/// Tabla de benchmarks en Markdown.
fn benchmark_table(text: &mut String, benchmarks: &[Benchmark]) {
    text.push_str("## Benchmarks\n\n");
    text.push_str("| Motor | Test | Tiempo (s) | Hilos | Loops | Verificación | Proceso |\n");
    text.push_str("| --- | --- | ---: | ---: | ---: | --- | --- |\n");
    for b in benchmarks {
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {} | {} | {} |",
            b.engine,
            b.label,
            b.seconds
                .map_or_else(|| "—".to_owned(), |s| format!("{s:.3}")),
            optional(b.threads),
            optional(b.loops),
            optional(b.verification.as_deref()),
            human(b.status)
        );
    }
    text.push('\n');
}

/// Resumen legible.
fn markdown(runner: &Runner, profile: &str, stamp: &Stamp, benchmarks: &[Benchmark]) -> String {
    let failures: Vec<&Outcome> = runner
        .outcomes
        .iter()
        .filter(|o| o.status.is_failure())
        .collect();
    let mut text = String::new();
    let _ = writeln!(text, "# Auditoría de GugolPi ({profile})\n");
    let _ = writeln!(text, "- Inicio: {}", stamp.iso);
    let _ = writeln!(text, "- Duración: {:.0} s", runner.elapsed());
    let _ = writeln!(
        text,
        "- Sistema: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    for (id, name) in [("git-commit", "Commit"), ("rustc", "rustc"), ("os", "SO")] {
        let _ = writeln!(text, "- {name}: {}", optional(first_line(runner, id)));
    }
    let _ = writeln!(
        text,
        "- Resultado: {} pasos, **{} fallos**\n",
        runner.outcomes.len(),
        failures.len()
    );

    if !failures.is_empty() {
        text.push_str("## Fallos\n\n");
        for outcome in &failures {
            let _ = writeln!(text, "### {} · {}\n", outcome.index, outcome.title);
            let _ = writeln!(text, "`{}`\n", outcome.command);
            let _ = writeln!(
                text,
                "{} · código {} · {}\n",
                human(outcome.status),
                optional(outcome.exit_code),
                optional(outcome.note.as_deref())
            );
            let _ = writeln!(
                text,
                "```text\n{}\n```\n",
                tail(runner, outcome.stderr.as_ref())
            );
        }
    }

    if !benchmarks.is_empty() {
        benchmark_table(&mut text, benchmarks);
    }

    text.push_str("## Pasos\n\n| # | Paso | Clase | Estado | Tiempo (s) | Nota |\n");
    text.push_str("| ---: | --- | --- | --- | ---: | --- |\n");
    for outcome in &runner.outcomes {
        let _ = writeln!(
            text,
            "| {} | {} | {} | {} | {:.1} | {} |",
            outcome.index,
            outcome.title,
            outcome.kind.name(),
            human(outcome.status),
            outcome.seconds,
            outcome.note.as_deref().unwrap_or("")
        );
    }
    text.push_str("\nLa salida completa de cada paso está en `logs/` y la traza en `audit.log`.\n");
    text
}

/// Escribe `summary.json` y `summary.md` en el directorio de la auditoría.
pub fn write(
    runner: &Runner,
    profile: &str,
    stamp: &Stamp,
    benchmarks: &[Benchmark],
) -> anyhow::Result<()> {
    let count = |status: Status| {
        runner
            .outcomes
            .iter()
            .filter(|o| o.status == status)
            .count()
    };
    let sysinfo = runner
        .outcomes
        .iter()
        .position(|o| o.id == "sysinfo" && o.kind == Kind::Run)
        .and_then(|index| runner.stdout_of(index))
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let summary = json!({
        "summary_version": SUMMARY_VERSION,
        "profile": profile,
        "started_utc": stamp.iso,
        "duration_seconds": runner.elapsed(),
        "host": {
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "target": env!("XTASK_TARGET"),
        },
        "sysinfo": sysinfo,
        "totals": {
            "steps": runner.outcomes.len(),
            "passed": count(Status::Passed),
            "failed": count(Status::Failed),
            "timed_out": count(Status::TimedOut),
            "skipped": count(Status::Skipped),
            "unavailable": count(Status::Unavailable),
        },
        "benchmarks": benchmarks.iter().map(Benchmark::to_json).collect::<Vec<_>>(),
        "steps": runner.outcomes.iter().map(outcome_json).collect::<Vec<_>>(),
    });
    let dir = runner.dir();
    std::fs::write(
        dir.join("summary.json"),
        serde_json::to_string_pretty(&summary)?,
    )
    .context("no se pudo escribir summary.json")?;
    std::fs::write(
        dir.join("summary.md"),
        markdown(runner, profile, stamp, benchmarks),
    )
    .context("no se pudo escribir summary.md")?;
    Ok(())
}

/// Comprime el directorio de la auditoría: `.tar.gz` con el `tar` del sistema (también lo trae
/// Windows 10 y posteriores) y, si no lo hay en Windows, `.zip` con PowerShell.
pub fn archive(parent: &Path, name: &str) -> anyhow::Result<PathBuf> {
    let tarball = parent.join(format!("{name}.tar.gz"));
    let tar = Command::new("tar")
        .current_dir(parent)
        .args(["-czf", &format!("{name}.tar.gz"), name])
        .status();
    if tar.is_ok_and(|status| status.success()) {
        return Ok(tarball);
    }
    anyhow::ensure!(cfg!(windows), "el tar del sistema no está o falló");
    let zip = parent.join(format!("{name}.zip"));
    let status = Command::new("powershell")
        .current_dir(parent)
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "Compress-Archive -Force -Path '{name}' -DestinationPath '{name}.zip'"
        ))
        .status()
        .context("no se pudo lanzar PowerShell")?;
    anyhow::ensure!(status.success(), "Compress-Archive falló: {status}");
    Ok(zip)
}
