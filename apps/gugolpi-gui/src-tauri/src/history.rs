//! Historial: los JSON de resultado guardados en el directorio de datos de la aplicación.

use std::path::{Path, PathBuf};

use gugolpi_core::RunResult;
use serde::Serialize;

/// Una entrada del historial.
#[derive(Clone, Debug, Serialize)]
pub struct HistoryEntry {
    /// Ruta completa del fichero.
    pub path: String,
    /// Nombre del fichero.
    pub file_name: String,
    /// Resultado.
    pub result: RunResult,
    /// `true` si el hash de integridad coincide.
    pub intact: bool,
}

/// Lee todos los resultados del directorio, del más reciente al más antiguo. Los ficheros que
/// no son resultados legibles (o usan un esquema más nuevo) se omiten.
pub fn load(dir: &Path) -> Result<Vec<HistoryEntry>, String> {
    let mut entries = Vec::new();
    let read = match std::fs::read_dir(dir) {
        Ok(read) => read,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
        Err(err) => return Err(format!("no se pudo leer {}: {err}", dir.display())),
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(results) = RunResult::parse_json(&text) else {
            continue;
        };
        for result in results {
            entries.push(HistoryEntry {
                file_name: path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                path: path.display().to_string(),
                intact: result.integrity_ok(),
                result,
            });
        }
    }
    entries.sort_by(|a, b| {
        b.result
            .timing
            .started_utc
            .cmp(&a.result.timing.started_utc)
    });
    Ok(entries)
}

/// Borra un fichero del historial. Sólo admite rutas dentro del directorio de resultados.
pub fn delete(dir: &Path, path: &str) -> Result<(), String> {
    let target = PathBuf::from(path);
    let canonical_dir = dir.canonicalize().map_err(|e| e.to_string())?;
    let canonical = target.canonicalize().map_err(|e| e.to_string())?;
    if !canonical.starts_with(&canonical_dir) || canonical.extension().is_none_or(|e| e != "json") {
        return Err("la ruta no pertenece al historial".to_owned());
    }
    std::fs::remove_file(&canonical).map_err(|e| format!("no se pudo borrar: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gugolpi_core::{CancelToken, Module, Progress, RunConfig, SystemInfo};

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gugolpi-gui-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        dir
    }

    fn sample_result() -> RunResult {
        let config = RunConfig::new(Module::Radical, "100000").expect("size");
        gugolpi_core::benchmark_for(Module::Radical)
            .expect("radical")
            .run(
                &config,
                &SystemInfo::collect(),
                &Progress::none(),
                &CancelToken::new(),
            )
            .expect("run")
    }

    #[test]
    fn load_reads_results_and_skips_garbage() {
        let dir = temp_dir("load");
        let result = sample_result();
        let path = result.save_to_dir(&dir).expect("save");
        std::fs::write(dir.join("basura.json"), "{\"hola\": 1}").expect("write");
        std::fs::write(dir.join("notas.txt"), "no es json").expect("write");
        let entries = load(&dir).expect("load");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, path.display().to_string());
        assert!(entries[0].intact);
        assert_eq!(load(&dir.join("no-existe")).expect("vacío").len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_only_accepts_json_inside_the_history_dir() {
        let dir = temp_dir("delete");
        let outside = temp_dir("delete-outside");
        let inside = sample_result().save_to_dir(&dir).expect("save");
        let foreign = sample_result().save_to_dir(&outside).expect("save");
        let text = dir.join("notas.json.txt");
        std::fs::write(&text, "x").expect("write");

        assert!(delete(&dir, &foreign.display().to_string()).is_err());
        assert!(foreign.exists(), "no debe tocar ficheros de fuera");
        assert!(delete(&dir, &text.display().to_string()).is_err());
        assert!(delete(&dir, "/ruta/que/no/existe.json").is_err());
        delete(&dir, &inside.display().to_string()).expect("borrar");
        assert!(!inside.exists());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
    }
}
