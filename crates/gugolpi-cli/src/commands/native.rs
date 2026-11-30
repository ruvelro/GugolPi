//! `gugolpi native`: modo nativo experimental.
//!
//! Los núcleos nativos están en C++ (`native/`) y se ejecutan como un proceso aparte,
//! `gugolpi-native`, que devuelve una línea JSON. Así el núcleo en Rust no cambia ni necesita
//! `unsafe`, y sus resultados no se confunden con los de los módulos oficiales (ADR-0009).

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};
use gugolpi_core::result::sha256_hex;
use serde::{Deserialize, Serialize};

use crate::cli::{GlobalArgs, NativeArgs, NativeTest};
use crate::debug;
use crate::exit::ExitCode;

/// Nombre del ejecutable de los núcleos nativos.
const HELPER: &str = if cfg!(windows) {
    "gugolpi-native.exe"
} else {
    "gugolpi-native"
};

/// Variable de entorno con la ruta de `gugolpi-native`.
const HELPER_ENV: &str = "GUGOLPI_NATIVE";

/// Referencia de dígitos del núcleo nativo de Pi (`tools/gen_native_pi_reference.py`).
const PI_REFERENCE: &str = include_str!("../../data/native_pi_reference.json");

/// Tiempo de una iteración del AGM.
#[derive(Debug, Deserialize, Serialize)]
struct NativeLoop {
    index: u32,
    seconds: f64,
    cumulative_seconds: f64,
}

/// Lo que devuelve `gugolpi-native --json`. Cada test rellena sus campos.
#[derive(Debug, Deserialize, Serialize)]
struct NativeOutcome {
    engine: String,
    test: String,
    size: String,
    seconds: f64,
    // wPrime
    #[serde(default, skip_serializing_if = "Option::is_none")]
    count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    threads: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    errors: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    verified: Option<bool>,
    // Pi
    #[serde(default, skip_serializing_if = "Option::is_none")]
    digits: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fft_length: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    radix: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    memory_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    initial_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    final_seconds: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    loops: Vec<NativeLoop>,
}

/// Resultado de cotejar un run nativo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Verification {
    /// El resultado coincide con la referencia o con su propia comprobación.
    Passed,
    /// No coincide.
    Failed,
    /// No hay referencia para ese tamaño.
    Unverified,
}

impl Verification {
    fn text(self) -> &'static str {
        match self {
            Verification::Passed => "verificado",
            Verification::Failed => "VERIFICACIÓN FALLIDA",
            Verification::Unverified => "sin referencia para este tamaño",
        }
    }
}

#[derive(Debug, Deserialize)]
struct PiReference {
    sizes: Vec<PiReferenceEntry>,
}

#[derive(Debug, Deserialize)]
struct PiReferenceEntry {
    digits: u64,
    checked_digits: usize,
    sha256: String,
}

/// Coteja los decimales que escribió el núcleo nativo (`3.` y los dígitos) con la referencia.
/// Los últimos decimales no entran: el núcleo trabaja sin cifras de guarda.
fn verify_pi_digits(text: &str, digits: u64) -> anyhow::Result<Verification> {
    let reference: PiReference =
        serde_json::from_str(PI_REFERENCE).context("referencia de Pi nativo ilegible")?;
    let Some(entry) = reference.sizes.iter().find(|e| e.digits == digits) else {
        debug!("sin referencia para {digits} dígitos");
        return Ok(Verification::Unverified);
    };
    let decimals = text.trim_end().strip_prefix("3.");
    debug!(
        "cotejo de Pi: {} decimales leídos, se comprueban {} · empieza por {:?} · acaba en {:?}",
        decimals.map_or(0, str::len),
        entry.checked_digits,
        decimals.and_then(|d| d.get(..32)),
        decimals.and_then(|d| d.get(d.len().saturating_sub(32)..))
    );
    let Some(prefix) = decimals.and_then(|d| d.get(..entry.checked_digits)) else {
        debug!("el fichero de dígitos no tiene la forma «3.» y decimales suficientes");
        return Ok(Verification::Failed);
    };
    let found = sha256_hex(prefix.as_bytes());
    debug!("sha256 esperado {} · obtenido {found}", entry.sha256);
    Ok(if found == entry.sha256 {
        Verification::Passed
    } else {
        Verification::Failed
    })
}

/// Busca `gugolpi-native`: ruta explícita, variable de entorno, junto al ejecutable y, por
/// último, donde lo deja `make` dentro del repositorio.
fn find_helper(explicit: Option<&Path>) -> anyhow::Result<PathBuf> {
    if let Some(path) = explicit {
        debug!("núcleo nativo indicado con --helper: {}", path.display());
        return Ok(path.to_path_buf());
    }
    if let Some(path) = std::env::var_os(HELPER_ENV) {
        debug!(
            "núcleo nativo indicado con {HELPER_ENV}: {}",
            path.display()
        );
        return Ok(PathBuf::from(path));
    }
    let beside_exe = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(HELPER)));
    let candidates = beside_exe
        .into_iter()
        .chain([Path::new("native").join("build").join(HELPER)]);
    for candidate in candidates {
        debug!(
            "busco el núcleo nativo en {} · {}",
            candidate.display(),
            if candidate.is_file() {
                "está"
            } else {
                "no está"
            }
        );
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    bail!(
        "no se encuentra {HELPER}: compílalo con `make -C native` o indica su ruta con --helper o {HELPER_ENV}"
    )
}

/// Lanza `gugolpi-native` y devuelve su resultado.
fn run_helper(helper: &Path, command: &mut Command) -> anyhow::Result<NativeOutcome> {
    if debug::enabled() {
        command.arg("--debug");
    }
    debug!("lanzo {command:?}");
    let started = std::time::Instant::now();
    let output = command
        .output()
        .with_context(|| format!("no se pudo ejecutar {}", helper.display()))?;
    debug!(
        "{} terminó con {} en {:.3} s · {} bytes de salida",
        helper.display(),
        output.status,
        started.elapsed().as_secs_f64(),
        output.stdout.len()
    );
    for line in String::from_utf8_lossy(&output.stderr).lines() {
        debug!("  nativo: {line}");
    }
    serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "{} no devolvió un resultado: {}",
            helper.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })
}

/// Ejecuta un test nativo, lo coteja y muestra su tiempo.
pub fn run(global: &GlobalArgs, args: &NativeArgs) -> anyhow::Result<ExitCode> {
    let helper = find_helper(args.helper.as_deref())?;
    let mut command = Command::new(&helper);
    command.arg(args.test.helper_name()).arg("--json");
    if let Some(size) = &args.size {
        command.args(["--size", size]);
    }

    let (outcome, verification) = match args.test {
        NativeTest::Pi => {
            // El núcleo escribe los dígitos, ya con el reloj parado, y aquí se cotejan.
            let digits_path = args.save_digits.clone().unwrap_or_else(|| {
                std::env::temp_dir().join(format!("gugolpi-native-pi-{}.txt", std::process::id()))
            });
            command.arg("--digits-out").arg(&digits_path);
            let outcome = run_helper(&helper, &mut command);
            let text = std::fs::read_to_string(&digits_path);
            if args.save_digits.is_none() {
                let _ = std::fs::remove_file(&digits_path);
            }
            let outcome = outcome?;
            let text =
                text.with_context(|| format!("no se pudo leer {}", digits_path.display()))?;
            let verification = verify_pi_digits(&text, outcome.digits.unwrap_or(0))?;
            (outcome, verification)
        }
        NativeTest::Wprime => {
            if let Some(threads) = args.threads {
                command.args(["--threads", &threads.to_string()]);
            }
            let outcome = run_helper(&helper, &mut command)?;
            let verification = if outcome.verified == Some(true) {
                Verification::Passed
            } else {
                Verification::Failed
            };
            (outcome, verification)
        }
    };

    if global.json {
        let doc = serde_json::json!({
            "experimental": true,
            "verification": verification,
            "result": outcome,
        });
        println!("{}", serde_json::to_string_pretty(&doc)?);
    } else if !global.quiet {
        for item in &outcome.loops {
            println!(
                "  loop {:>2}  {:>8.3} s  (acumulado {:>8.3} s)",
                item.index, item.seconds, item.cumulative_seconds
            );
        }
        let detail = match outcome.threads {
            Some(threads) => format!(" · {threads} hilos"),
            None => String::new(),
        };
        println!(
            "Nativo experimental · {} {}{} · {:.3} s · {}",
            outcome.test,
            outcome.size,
            detail,
            outcome.seconds,
            verification.text()
        );
        println!("No es la cifra del original ni puntúa: para esa, el modo clásico.");
    }
    Ok(if verification == Verification::Failed {
        ExitCode::VerificationFailed
    } else {
        ExitCode::Ok
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pi_digits_are_checked_against_the_reference_prefix() {
        // 16K: los 100 primeros decimales conocidos no bastan, así que sólo se prueban los
        // caminos de fallo y de tamaño sin referencia.
        assert_eq!(
            verify_pi_digits("3.1415", 12_345).expect("verify"),
            Verification::Unverified
        );
        assert_eq!(
            verify_pi_digits("3.1415", 16_384).expect("verify"),
            Verification::Failed
        );
        let wrong = format!("3.{}", "1".repeat(16_384));
        assert_eq!(
            verify_pi_digits(&wrong, 16_384).expect("verify"),
            Verification::Failed
        );
    }

    #[test]
    fn reference_covers_every_classic_size() {
        let reference: PiReference = serde_json::from_str(PI_REFERENCE).expect("json");
        assert_eq!(reference.sizes.len(), 12);
        assert!(
            reference
                .sizes
                .iter()
                .all(|e| e.checked_digits as u64 + 16 == e.digits && e.sha256.len() == 64)
        );
    }
}
