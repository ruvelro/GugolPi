//! Resultado de un run: serializable, autocontenido y sellado con un hash de integridad.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::{Module, RunConfig};
use crate::error::{Error, Result};
use crate::score::{CODE_PATH, SCORE_VERSION};
use crate::sysinfo::SystemInfo;

/// Versión del esquema del fichero de resultado. Sube sólo con cambios incompatibles.
pub const SCHEMA_VERSION: u32 = 1;

/// Resultado completo de un run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    /// Versión del esquema de este fichero.
    pub schema_version: u32,
    /// Qué build produjo el resultado.
    pub tool: ToolInfo,
    /// Máquina en la que corrió.
    pub system: SystemInfo,
    /// Qué se ejecutó.
    pub test: TestInfo,
    /// Tiempos medidos.
    pub timing: Timing,
    /// Verificación matemática.
    pub verification: Verification,
    /// `true` si el run puntúa oficialmente (tamaño oficial, sin opciones que alteren la carga,
    /// verificación correcta).
    pub official: bool,
    /// SHA-256 del JSON canónico (todo menos este campo). `None` hasta que se sella.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrity: Option<String>,
}

impl RunResult {
    /// Calcula y guarda el hash de integridad.
    pub fn seal(&mut self) {
        self.integrity = None;
        self.integrity = Some(self.canonical_digest());
    }

    /// `true` si el hash guardado coincide con el contenido.
    pub fn integrity_ok(&self) -> bool {
        match &self.integrity {
            None => false,
            Some(stored) => {
                let mut unsealed = self.clone();
                unsealed.integrity = None;
                *stored == unsealed.canonical_digest()
            }
        }
    }

    /// Lee uno o varios resultados de un texto JSON (un objeto o una lista de objetos),
    /// comprobando antes que el esquema sea uno que esta build entienda.
    pub fn parse_json(text: &str) -> Result<Vec<RunResult>> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| Error::InvalidResult(e.to_string()))?;
        let items: Vec<serde_json::Value> = match value {
            serde_json::Value::Array(items) => items,
            object @ serde_json::Value::Object(_) => vec![object],
            _ => {
                return Err(Error::InvalidResult(
                    "se esperaba un objeto o una lista".to_owned(),
                ));
            }
        };
        items
            .into_iter()
            .map(|item| {
                let found = item
                    .get("schema_version")
                    .and_then(serde_json::Value::as_u64)
                    .ok_or_else(|| Error::InvalidResult("falta schema_version".to_owned()))?;
                if found > u64::from(SCHEMA_VERSION) {
                    return Err(Error::UnsupportedSchema {
                        found,
                        supported: SCHEMA_VERSION,
                    });
                }
                serde_json::from_value(item).map_err(|e| Error::InvalidResult(e.to_string()))
            })
            .collect()
    }

    /// Guarda el resultado como JSON legible en `dir` con un nombre único
    /// (`<módulo>-<tamaño>-<modo>-<inicio UTC>[-n].json`) y devuelve la ruta.
    pub fn save_to_dir(&self, dir: &std::path::Path) -> Result<std::path::PathBuf> {
        let io = |path: &std::path::Path, source| Error::Io {
            path: path.display().to_string(),
            source,
        };
        std::fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
        let cfg = &self.test.config;
        let stamp = self.timing.started_utc.replace([':', '-'], "");
        let stem = format!("{}-{}-{}-{stamp}", cfg.module, cfg.size, cfg.mode);
        let mut path = dir.join(format!("{stem}.json"));
        let mut counter = 1;
        while path.exists() {
            path = dir.join(format!("{stem}-{counter}.json"));
            counter += 1;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| Error::Internal(format!("no se pudo serializar: {e}")))?;
        std::fs::write(&path, json).map_err(|e| io(&path, e))?;
        Ok(path)
    }

    fn canonical_digest(&self) -> String {
        // serde_json serializa los campos en orden de declaración, sin espacios: eso es el
        // formato canónico. Un fallo de serialización es imposible para estos tipos.
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        sha256_hex(&bytes)
    }
}

/// SHA-256 en hexadecimal minúsculo.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest
        .iter()
        .fold(String::with_capacity(64), |mut acc, byte| {
            let _ = write!(acc, "{byte:02x}");
            acc
        })
}

/// Build que produjo el resultado.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolInfo {
    /// Siempre `gugolpi`.
    pub name: String,
    /// Versión semántica del crate.
    pub version: String,
    /// Versión de puntuación ([`SCORE_VERSION`]).
    pub score_version: u32,
    /// Commit de git de la build (con sufijo `-dirty` si había cambios sin commitear), o
    /// `unknown`.
    pub commit: String,
    /// Ruta de cálculo usada ([`CODE_PATH`]). Siempre `scalar` en esta versión; la capacidad
    /// SIMD de la CPU va aparte, en `system.simd_level`.
    pub simd_level: String,
}

impl ToolInfo {
    /// Información de esta build.
    pub fn current() -> Self {
        Self {
            name: "gugolpi".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            score_version: SCORE_VERSION,
            commit: env!("GUGOLPI_COMMIT").to_owned(),
            simd_level: CODE_PATH.to_owned(),
        }
    }
}

/// Qué se ejecutó.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestInfo {
    /// Configuración completa del run.
    #[serde(flatten)]
    pub config: RunConfig,
    /// Hilos realmente usados.
    pub threads_used: usize,
    /// `true` si se pidió afinidad y el sistema fijó todos los hilos a un núcleo.
    #[serde(default)]
    pub affinity_applied: bool,
    /// `true` si se pidió prioridad alta y el sistema la concedió a todos los hilos.
    #[serde(default)]
    pub priority_applied: bool,
}

/// Lo que ocurrió de verdad con los hilos de un run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Execution {
    /// Hilos usados.
    pub threads_used: usize,
    /// Afinidad concedida a todos los hilos.
    pub affinity_applied: bool,
    /// Prioridad alta concedida a todos los hilos.
    pub priority_applied: bool,
}

/// Tiempos medidos. Sólo se cronometra el cálculo, nunca la E/S ni la conversión de dígitos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timing {
    /// Instante de inicio en UTC, RFC 3339.
    pub started_utc: String,
    /// Tiempo total de cálculo en segundos.
    pub total_seconds: f64,
    /// Tiempo por loop (sólo Pi), en segundos.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loops: Vec<LoopTiming>,
    /// Tiempo de trabajo de cada hilo, en segundos.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub per_thread_seconds: Vec<f64>,
    /// Unidades procesadas por segundo.
    pub throughput: f64,
    /// Unidad del throughput (`digits/s`, `numbers/s`).
    pub throughput_unit: String,
}

impl Timing {
    /// Tiempo del hilo más lento, el más rápido y la media, si hay datos por hilo.
    pub fn thread_spread(&self) -> Option<(f64, f64, f64)> {
        if self.per_thread_seconds.is_empty() {
            return None;
        }
        let max = self
            .per_thread_seconds
            .iter()
            .copied()
            .fold(f64::MIN, f64::max);
        let min = self
            .per_thread_seconds
            .iter()
            .copied()
            .fold(f64::MAX, f64::min);
        let mean =
            self.per_thread_seconds.iter().sum::<f64>() / self.per_thread_seconds.len() as f64;
        Some((min, max, mean))
    }
}

/// Un loop de Pi, como la línea "Loop n" de SuperPi.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoopTiming {
    /// Índice del loop, empezando en 1.
    pub index: u32,
    /// Duración del loop en segundos.
    pub seconds: f64,
    /// Tiempo acumulado en segundos.
    pub cumulative_seconds: f64,
}

/// Estado de la verificación matemática.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerificationStatus {
    /// El resultado coincide con la referencia.
    Passed,
    /// El resultado no coincide: CPU inestable o bug.
    Failed,
    /// No hay referencia con la que cotejar (tamaño libre o extendido sin tabla).
    Unverified,
}

/// Motivo, legible por máquina, de una verificación fallida o sin referencia. El texto para
/// humanos va en `detail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum VerificationReason {
    /// El hash de los dígitos (Pi) no coincide con la referencia.
    DigestMismatch,
    /// El error de redondeo de la FFT superó el límite (Pi).
    FftRounding,
    /// Algún valor no cumplió la tolerancia `x² = k` (Radical).
    ToleranceErrors,
    /// Los hilos no cubrieron el rango completo (Radical).
    IncompleteRange,
    /// π(N) o la suma de primos no coincide con la referencia (Zeta).
    CountMismatch,
    /// El checksum determinista no coincide con la referencia (Radical).
    ChecksumMismatch,
    /// No hay referencia embebida para este tamaño.
    NoReference,
}

/// Verificación matemática del run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verification {
    /// Estado global.
    pub status: VerificationStatus,
    /// Valores que fallaron (Radical) o discrepancias contadas.
    pub errors: u64,
    /// Hash de dígitos (Pi), checksum (Radical, Zeta) en hexadecimal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    /// Error máximo de redondeo de la FFT (sólo Pi).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_fft_error: Option<f64>,
    /// Motivo legible por máquina cuando no es `passed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<VerificationReason>,
    /// Explicación legible cuando falla o no hay referencia.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl Verification {
    /// Verificación correcta sin más datos.
    pub(crate) fn passed(digest: Option<String>) -> Self {
        Self {
            status: VerificationStatus::Passed,
            errors: 0,
            digest,
            max_fft_error: None,
            reason: None,
            detail: None,
        }
    }

    /// `true` si la verificación pasó.
    pub fn is_passed(&self) -> bool {
        self.status == VerificationStatus::Passed
    }

    /// Marca la verificación como fallida con motivo y texto.
    pub(crate) fn fail(&mut self, reason: VerificationReason, errors: u64, detail: String) {
        self.status = VerificationStatus::Failed;
        self.errors += errors;
        self.reason = Some(reason);
        self.detail = Some(detail);
    }

    /// Marca la verificación como sin referencia (sólo si no ha fallado ya).
    pub(crate) fn unverified(&mut self, detail: String) {
        if self.status != VerificationStatus::Failed {
            self.status = VerificationStatus::Unverified;
            self.reason = Some(VerificationReason::NoReference);
            self.detail = Some(detail);
        }
    }
}

/// Construye un resultado a partir de sus partes, calcula `official` y lo sella.
pub(crate) fn build_sealed(
    config: &RunConfig,
    system: &SystemInfo,
    execution: Execution,
    timing: Timing,
    verification: Verification,
) -> RunResult {
    let official = config.is_official() && verification.is_passed();
    let mut result = RunResult {
        schema_version: SCHEMA_VERSION,
        tool: ToolInfo::current(),
        system: system.clone(),
        test: TestInfo {
            config: config.clone(),
            threads_used: execution.threads_used,
            affinity_applied: execution.affinity_applied,
            priority_applied: execution.priority_applied,
        },
        timing,
        verification,
        official,
        integrity: None,
    };
    result.seal();
    result
}

/// Unidad de throughput de cada módulo.
pub(crate) fn throughput_unit(module: Module) -> &'static str {
    match module {
        Module::Pi => "digits/s",
        Module::Radical | Module::Zeta => "numbers/s",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Module;

    fn sample() -> RunResult {
        let config = RunConfig::new(Module::Radical, "32M").expect("size");
        let timing = Timing {
            started_utc: "2026-09-24T00:00:00Z".to_owned(),
            total_seconds: 1.5,
            loops: Vec::new(),
            per_thread_seconds: vec![1.4, 1.5],
            throughput: 1.0,
            throughput_unit: "numbers/s".to_owned(),
        };
        let execution = Execution {
            threads_used: 2,
            ..Execution::default()
        };
        build_sealed(
            &config,
            &SystemInfo::placeholder(),
            execution,
            timing,
            Verification::passed(Some("00".to_owned())),
        )
    }

    #[test]
    fn sealed_result_verifies_and_round_trips() {
        let result = sample();
        assert!(result.integrity_ok());
        let json = serde_json::to_string_pretty(&result).expect("json");
        let back: RunResult = serde_json::from_str(&json).expect("parse");
        assert_eq!(back, result);
        assert!(back.integrity_ok());
        assert_eq!(result.tool.simd_level, "scalar");
    }

    #[test]
    fn integrity_survives_pretty_json_with_awkward_floats() {
        // serde_json necesita `float_roundtrip` para que estos valores vuelvan bit a bit.
        let mut result = sample();
        result.timing.total_seconds = 4.003_214_667;
        result.timing.throughput = 261_933.492_761_156_5;
        result.timing.per_thread_seconds = vec![
            4.001_138_875,
            1.0 / 3.0,
            0.1 + 0.2,
            1e-7,
            123_456_789.123_456_78,
        ];
        result.verification.max_fft_error = Some(5.9e-3);
        result.seal();
        let json = serde_json::to_string_pretty(&result).expect("json");
        let back: RunResult = serde_json::from_str(&json).expect("parse");
        assert!(back.integrity_ok());
        assert_eq!(back, result);
    }

    #[test]
    fn tampering_breaks_integrity() {
        let mut result = sample();
        result.timing.total_seconds = 0.1;
        assert!(!result.integrity_ok());
    }

    #[test]
    fn official_requires_passing_verification() {
        let mut result = sample();
        assert!(result.official);
        result.verification.fail(
            VerificationReason::ToleranceErrors,
            3,
            "tres raíces mal".to_owned(),
        );
        let config = result.test.config.clone();
        let rebuilt = build_sealed(
            &config,
            &result.system,
            Execution::default(),
            result.timing.clone(),
            result.verification.clone(),
        );
        assert!(!rebuilt.official);
        assert_eq!(
            rebuilt.verification.reason,
            Some(VerificationReason::ToleranceErrors)
        );
        assert_eq!(rebuilt.verification.errors, 3);
    }

    #[test]
    fn unverified_does_not_override_failed() {
        let mut v = Verification::passed(None);
        v.fail(VerificationReason::DigestMismatch, 1, "x".to_owned());
        v.unverified("y".to_owned());
        assert_eq!(v.status, VerificationStatus::Failed);
        assert_eq!(v.reason, Some(VerificationReason::DigestMismatch));
    }

    #[test]
    fn parse_json_accepts_object_and_list() {
        let result = sample();
        let one = serde_json::to_string(&result).expect("json");
        let many = serde_json::to_string(&vec![result.clone(), result.clone()]).expect("json");
        assert_eq!(RunResult::parse_json(&one).expect("one").len(), 1);
        assert_eq!(RunResult::parse_json(&many).expect("many").len(), 2);
        assert_eq!(RunResult::parse_json(&one).expect("one")[0], result);
    }

    #[test]
    fn parse_json_rejects_newer_schema_and_garbage() {
        let mut value: serde_json::Value = serde_json::to_value(sample()).expect("value");
        value["schema_version"] = serde_json::json!(99);
        let err = RunResult::parse_json(&value.to_string()).expect_err("esquema futuro");
        assert!(matches!(
            err,
            Error::UnsupportedSchema {
                found: 99,
                supported: SCHEMA_VERSION
            }
        ));
        assert!(matches!(
            RunResult::parse_json("{\"hola\": 1}"),
            Err(Error::InvalidResult(_))
        ));
        assert!(matches!(
            RunResult::parse_json("42"),
            Err(Error::InvalidResult(_))
        ));
    }

    #[test]
    fn thread_spread() {
        let result = sample();
        let (min, max, mean) = result.timing.thread_spread().expect("spread");
        assert!((min - 1.4).abs() < 1e-12);
        assert!((max - 1.5).abs() < 1e-12);
        assert!((mean - 1.45).abs() < 1e-12);
    }
}
