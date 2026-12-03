//! Modo clásico: catálogo de los binarios originales que acompañan al repositorio.
//!
//! El modo clásico no reimplementa nada: ejecuta los programas originales (Super PI Mod 1.5 XS,
//! wPrime 1.55) para que la cifra sea la suya, no una aproximación (ADR-0009). Este módulo sólo
//! sabe qué binarios son, de dónde salieron y cómo comprobar que no se han alterado; lanzarlos
//! es trabajo del crate `gugolpi-classic` (ADR-0010).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::result::sha256_hex;

const JSON: &str = include_str!("../data/classic_manifest.json");

/// Directorio de los binarios originales, relativo a la raíz del repositorio.
pub const DEFAULT_DIR: &str = "third_party/classic";

#[derive(Debug, Deserialize)]
struct Manifest {
    programs: Vec<ClassicProgram>,
}

/// Un programa original incluido en el repositorio.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ClassicProgram {
    /// Identificador estable (`superpi`, `wprime`).
    pub id: String,
    /// Nombre para mostrar.
    pub name: String,
    /// Versión del original.
    pub version: String,
    /// Subdirectorio dentro del directorio de binarios clásicos.
    pub directory: String,
    /// Nombre del ejecutable dentro de `directory`.
    pub executable: String,
    /// SHA-256 esperado del ejecutable, en hexadecimal minúsculo.
    pub sha256: String,
    /// Tamaño esperado del ejecutable en bytes.
    pub size_bytes: u64,
    /// De dónde se descargó.
    pub source: String,
    /// Condiciones de redistribución declaradas por el autor.
    pub license: String,
    /// Tests que ofrece el original, con sus nombres de siempre.
    pub tests: Vec<String>,
    /// Particularidades que condicionan cómo lanzarlo.
    pub notes: String,
}

impl ClassicProgram {
    /// Ruta del ejecutable dentro de `root`.
    pub fn executable_path(&self, root: &Path) -> PathBuf {
        root.join(&self.directory).join(&self.executable)
    }

    /// Comprueba que el ejecutable existe en `root` y es byte a byte el original.
    pub fn check(&self, root: &Path) -> Result<BinaryStatus> {
        let path = self.executable_path(root);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(self.check_bytes(&bytes)),
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                Ok(BinaryStatus::Missing)
            }
            Err(source) => Err(Error::Io {
                path: path.display().to_string(),
                source,
            }),
        }
    }

    /// Comprueba que `bytes` es byte a byte el ejecutable original.
    pub fn check_bytes(&self, bytes: &[u8]) -> BinaryStatus {
        let found = sha256_hex(bytes);
        if found == self.sha256 {
            BinaryStatus::Intact
        } else {
            BinaryStatus::Modified { found }
        }
    }
}

/// Estado de un binario original en disco.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BinaryStatus {
    /// Presente y con el hash del original.
    Intact,
    /// No está en el directorio.
    Missing,
    /// Está, pero su hash no es el del original.
    Modified {
        /// SHA-256 encontrado.
        found: String,
    },
}

/// Si esta máquina puede ejecutar los originales, que son programas de Windows para x86.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HostSupport {
    /// Windows sobre x86 o x86-64: se ejecutan tal cual.
    Native,
    /// Windows sobre ARM64: se ejecutan bajo la emulación x86 del sistema, así que el tiempo no
    /// es comparable con el de una CPU x86.
    Emulated,
    /// Cualquier otro sistema: no se pueden ejecutar.
    Unsupported,
}

impl HostSupport {
    /// Soporte de la máquina para la que se compiló este binario.
    pub fn current() -> Self {
        if !cfg!(windows) {
            Self::Unsupported
        } else if cfg!(any(target_arch = "x86", target_arch = "x86_64")) {
            Self::Native
        } else {
            Self::Emulated
        }
    }
}

/// Todos los programas originales del catálogo.
pub fn programs() -> &'static [ClassicProgram] {
    static PROGRAMS: OnceLock<Vec<ClassicProgram>> = OnceLock::new();
    PROGRAMS.get_or_init(|| {
        serde_json::from_str::<Manifest>(JSON)
            .map(|m| m.programs)
            .unwrap_or_default()
    })
}

/// El programa con ese identificador, si está en el catálogo.
pub fn program(id: &str) -> Option<&'static ClassicProgram> {
    programs().iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(DEFAULT_DIR)
    }

    #[test]
    fn manifest_lists_both_originals() {
        assert_eq!(programs().len(), 2);
        let superpi = program("superpi").expect("superpi");
        assert!(superpi.tests.iter().any(|t| t == "32M"));
        assert_eq!(program("wprime").expect("wprime").tests, ["32M", "1024M"]);
        assert!(program("otro").is_none());
        assert!(programs().iter().all(|p| p.sha256.len() == 64));
    }

    #[test]
    fn bundled_binaries_are_the_originals() {
        for p in programs() {
            assert_eq!(
                p.check(&repo_dir()).expect("check"),
                BinaryStatus::Intact,
                "{}",
                p.id
            );
            let size = std::fs::metadata(p.executable_path(&repo_dir()))
                .expect("metadata")
                .len();
            assert_eq!(size, p.size_bytes, "{}", p.id);
        }
    }

    #[test]
    fn missing_and_modified_are_told_apart() {
        let p = program("wprime").expect("wprime");
        let dir = std::env::temp_dir().join(format!("gugolpi-classic-{}", std::process::id()));
        assert_eq!(p.check(&dir).expect("check"), BinaryStatus::Missing);
        std::fs::create_dir_all(dir.join(&p.directory)).expect("mkdir");
        std::fs::write(p.executable_path(&dir), b"otro contenido").expect("write");
        assert!(matches!(
            p.check(&dir).expect("check"),
            BinaryStatus::Modified { .. }
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
