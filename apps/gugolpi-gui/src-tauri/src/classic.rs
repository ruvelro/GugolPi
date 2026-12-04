//! Modo clásico en la interfaz: catálogo de los binarios originales y su ejecución.
//!
//! Usa la misma reserva de sesión que los módulos de GugolPi, así que no puede coincidir con
//! otro benchmark y se cancela con `cancel_session`. Un run clásico no es un `RunResult` y no
//! se guarda en el historial (ADR-0010).
//!
//! Eventos:
//! - `classic-started` `{ program, name, test }`
//! - `classic-trace` `{ line }`: lo que hace el lanzador y lo que escribe el programa
//! - `classic-finished` `{ outcome: "done", result }`, `{ outcome: "cancelled" }` o
//!   `{ outcome: "failed", message }`

#![allow(clippy::needless_pass_by_value)]

use std::path::PathBuf;
use std::thread;

use gugolpi_classic::{ClassicRun, DEFAULT_TIMEOUT, Request, SUPERPI};
use gugolpi_core::CancelToken;
use gugolpi_core::classic::{self, BinaryStatus, ClassicProgram, HostSupport};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::state::AppState;

/// Un programa original, tal como lo muestra la interfaz.
#[derive(Clone, Serialize)]
pub struct ClassicProgramInfo {
    /// Identificador (`superpi`, `wprime`).
    pub id: String,
    /// Nombre.
    pub name: String,
    /// Versión.
    pub version: String,
    /// Tests que ofrece.
    pub tests: Vec<String>,
    /// Test preseleccionado.
    pub default_test: String,
    /// Si admite elegir el número de hilos.
    pub threaded: bool,
    /// Si el binario está y es el original.
    #[serde(flatten)]
    pub status: BinaryStatus,
}

/// Catálogo del modo clásico para esta máquina.
#[derive(Clone, Serialize)]
pub struct ClassicCatalog {
    /// Si esta máquina puede ejecutar los originales.
    pub host_support: HostSupport,
    /// Programas incluidos.
    pub programs: Vec<ClassicProgramInfo>,
}

/// Petición de un run clásico desde la interfaz.
#[derive(Clone, Debug, Deserialize)]
pub struct ClassicRequest {
    /// Identificador del programa.
    pub program: String,
    /// Test, con el nombre del original.
    pub test: String,
    /// Hilos de wPrime; sin valor usa todas las CPU lógicas.
    #[serde(default)]
    pub threads: Option<u32>,
    /// Muestra la ventana del programa en vez de ocultarla.
    #[serde(default)]
    pub show: bool,
}

#[derive(Clone, Serialize)]
struct ClassicStarted {
    program: String,
    name: String,
    test: String,
}

#[derive(Clone, Serialize)]
struct ClassicTrace {
    line: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
enum ClassicFinished {
    Done { result: Box<ClassicRun> },
    Cancelled,
    Failed { message: String },
}

fn emit<T: Serialize + Clone>(app: &AppHandle, name: &str, payload: T) {
    if let Err(err) = app.emit(name, payload) {
        eprintln!("no se pudo emitir {name}: {err}");
    }
}

/// Directorio de los binarios originales: viajan como recurso de la aplicación.
fn binaries_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .resource_dir()
        .map(|dir| dir.join("classic"))
        .map_err(|e| e.to_string())
}

fn default_test(program: &ClassicProgram) -> String {
    let preferred = if program.id == SUPERPI { "1M" } else { "32M" };
    program
        .tests
        .iter()
        .find(|test| *test == preferred)
        .or_else(|| program.tests.first())
        .cloned()
        .unwrap_or_default()
}

/// Programas originales, su estado en disco y si esta máquina puede ejecutarlos.
#[tauri::command]
pub fn classic_catalog(app: AppHandle) -> Result<ClassicCatalog, String> {
    let host_support = HostSupport::current();
    let dir = binaries_dir(&app)?;
    let mut programs = Vec::new();
    for program in classic::programs() {
        // Donde no se pueden ejecutar tampoco se distribuyen: no hay nada que comprobar.
        let status = if host_support == HostSupport::Unsupported {
            BinaryStatus::Missing
        } else {
            program.check(&dir).map_err(|e| e.to_string())?
        };
        programs.push(ClassicProgramInfo {
            id: program.id.clone(),
            name: program.name.clone(),
            version: program.version.clone(),
            tests: program.tests.clone(),
            default_test: default_test(program),
            threaded: program.id != SUPERPI,
            status,
        });
    }
    Ok(ClassicCatalog {
        host_support,
        programs,
    })
}

/// Lanza un original en segundo plano. Falla si ya hay una ejecución en curso.
#[tauri::command]
pub fn start_classic(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ClassicRequest,
) -> Result<(), String> {
    let program = classic::program(&request.program)
        .ok_or_else(|| format!("no existe el programa «{}»", request.program))?;
    let dir = binaries_dir(&app)?;
    let cancel = state.begin_session()?;
    let worker_app = app.clone();
    let spawned = thread::Builder::new()
        .name("gugolpi-classic".to_owned())
        .spawn(move || run(&worker_app, program, &dir, &request, &cancel));
    match spawned {
        Ok(_) => Ok(()),
        Err(err) => {
            state.end_session();
            Err(format!("no se pudo crear el hilo de ejecución: {err}"))
        }
    }
}

fn run(
    app: &AppHandle,
    program: &ClassicProgram,
    dir: &std::path::Path,
    request: &ClassicRequest,
    cancel: &CancelToken,
) {
    emit(
        app,
        "classic-started",
        ClassicStarted {
            program: program.id.clone(),
            name: format!("{} {}", program.name, program.version),
            test: request.test.clone(),
        },
    );
    let outcome = gugolpi_classic::run(
        &Request {
            program,
            dir,
            test: &request.test,
            threads: request.threads,
            show: request.show,
            timeout: DEFAULT_TIMEOUT,
            cancel,
        },
        &mut |line| {
            emit(
                app,
                "classic-trace",
                ClassicTrace {
                    line: line.to_owned(),
                },
            );
        },
    );
    app.state::<AppState>().end_session();
    emit(
        app,
        "classic-finished",
        match outcome {
            Ok(result) => ClassicFinished::Done {
                result: Box::new(result),
            },
            Err(gugolpi_classic::Error::Cancelled) => ClassicFinished::Cancelled,
            Err(err) => ClassicFinished::Failed {
                message: err.to_string(),
            },
        },
    );
}
