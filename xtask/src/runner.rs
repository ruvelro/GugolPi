//! Ejecuta los pasos de la auditoría: lanza cada proceso con un límite de tiempo, guarda su
//! salida en ficheros y lo apunta todo en `audit.log`.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::Context;

/// Qué clase de paso es; decide cómo se interpreta un fallo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Dato del entorno (versión de una herramienta). Si falta, no es un fallo.
    Info,
    /// Comprobación del código: formato, clippy, tests.
    Check,
    /// Compilación.
    Build,
    /// Ejecución de un benchmark o de un comando de la CLI.
    Run,
    /// Exploración de los binarios originales en Windows.
    Probe,
}

impl Kind {
    /// Nombre estable para `summary.json`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Info => "info",
            Kind::Check => "check",
            Kind::Build => "build",
            Kind::Run => "run",
            Kind::Probe => "probe",
        }
    }
}

/// Cómo acabó un paso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Terminó con código 0.
    Passed,
    /// Terminó con otro código o no se pudo lanzar.
    Failed,
    /// Superó el límite de tiempo y se mató.
    TimedOut,
    /// No se ejecutó; la nota dice por qué.
    Skipped,
    /// Paso informativo cuya herramienta no está en esta máquina.
    Unavailable,
}

impl Status {
    /// Nombre estable para `summary.json`.
    pub fn name(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::Failed => "failed",
            Status::TimedOut => "timed_out",
            Status::Skipped => "skipped",
            Status::Unavailable => "unavailable",
        }
    }

    /// Indica si el paso cuenta como un fallo de la auditoría.
    pub fn is_failure(self) -> bool {
        matches!(self, Status::Failed | Status::TimedOut)
    }
}

/// Un paso por ejecutar.
pub struct Step {
    /// Identificador corto, apto para nombre de fichero.
    pub id: String,
    /// Descripción legible.
    pub title: String,
    /// Clase de paso.
    pub kind: Kind,
    /// Proceso a lanzar, con su directorio y entorno.
    pub command: Command,
    /// Tiempo máximo antes de matarlo.
    pub timeout: Duration,
}

/// Resultado de un paso.
pub struct Outcome {
    /// Número de orden dentro de la auditoría.
    pub index: usize,
    /// Identificador del paso.
    pub id: String,
    /// Descripción legible.
    pub title: String,
    /// Clase de paso.
    pub kind: Kind,
    /// Línea de órdenes lanzada.
    pub command: String,
    /// Cómo acabó.
    pub status: Status,
    /// Código de salida, si el proceso llegó a terminar por sí mismo.
    pub exit_code: Option<i32>,
    /// Tiempo de pared del proceso.
    pub seconds: f64,
    /// Fichero con su salida estándar, relativo al directorio de la auditoría.
    pub stdout: Option<String>,
    /// Fichero con su salida de error, relativo al directorio de la auditoría.
    pub stderr: Option<String>,
    /// Aclaración: motivo de un salto, error al lanzar, etc.
    pub note: Option<String>,
}

/// Lanza pasos y acumula sus resultados.
pub struct Runner {
    dir: PathBuf,
    log: File,
    started: Instant,
    verbose: bool,
    /// Resultados en orden de ejecución.
    pub outcomes: Vec<Outcome>,
}

/// Texto de una línea de órdenes, con el directorio y las variables que se le fijan.
pub fn describe(command: &Command) -> String {
    let mut text = String::new();
    for (key, value) in command.get_envs() {
        let value = value.map(|v| v.to_string_lossy().into_owned());
        let _ = write!(
            text,
            "{}={} ",
            key.to_string_lossy(),
            value.unwrap_or_default()
        );
    }
    text.push_str(&command.get_program().to_string_lossy());
    for arg in command.get_args() {
        let arg = arg.to_string_lossy();
        if arg.is_empty() || arg.contains(' ') {
            let _ = write!(text, " \"{arg}\"");
        } else {
            let _ = write!(text, " {arg}");
        }
    }
    text
}

impl Runner {
    /// Prepara el directorio de la auditoría (con `logs/`) y abre `audit.log`.
    pub fn new(dir: &Path, verbose: bool) -> anyhow::Result<Self> {
        std::fs::create_dir_all(dir.join("logs"))
            .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        let log = File::create(dir.join("audit.log")).context("no se pudo crear audit.log")?;
        Ok(Self {
            dir: dir.to_path_buf(),
            log,
            started: Instant::now(),
            verbose,
            outcomes: Vec::new(),
        })
    }

    /// Directorio de la auditoría.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Segundos desde que empezó la auditoría.
    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Apunta una línea en `audit.log` (y en pantalla con `--verbose`).
    pub fn log(&mut self, message: &str) {
        let line = format!("[{:>9.3}] {message}", self.elapsed());
        // Si el registro no se puede escribir, la auditoría sigue: el resumen lo dirá todo.
        let _ = writeln!(self.log, "{line}");
        if self.verbose {
            eprintln!("{line}");
        }
    }

    /// Apunta un paso que no se ejecuta y por qué.
    pub fn skip(&mut self, id: &str, title: &str, kind: Kind, reason: &str) {
        let index = self.outcomes.len() + 1;
        self.log(&format!("paso {index} «{id}» saltado: {reason}"));
        println!("[{index:>2}] {title} … saltado ({reason})");
        self.outcomes.push(Outcome {
            index,
            id: id.to_owned(),
            title: title.to_owned(),
            kind,
            command: String::new(),
            status: Status::Skipped,
            exit_code: None,
            seconds: 0.0,
            stdout: None,
            stderr: None,
            note: Some(reason.to_owned()),
        });
    }

    /// Ejecuta un paso y devuelve su resultado, ya guardado en [`Runner::outcomes`].
    pub fn run(&mut self, mut step: Step) -> &mut Outcome {
        let index = self.outcomes.len() + 1;
        let command = describe(&step.command);
        let cwd = step
            .command
            .get_current_dir()
            .map_or_else(|| ".".to_owned(), |dir| dir.display().to_string());
        self.log(&format!(
            "paso {index} «{}» ({}): {command}",
            step.id,
            step.kind.name()
        ));
        self.log(&format!(
            "  directorio: {cwd} · límite: {} s",
            step.timeout.as_secs()
        ));
        print!("[{index:>2}] {} … ", step.title);
        let _ = std::io::stdout().flush();

        let stdout_name = format!("logs/{index:02}-{}.stdout.txt", step.id);
        let stderr_name = format!("logs/{index:02}-{}.stderr.txt", step.id);
        let started = Instant::now();
        let (status, exit_code, note) =
            self.execute(&mut step, &stdout_name, &stderr_name, started);
        let seconds = started.elapsed().as_secs_f64();

        self.log(&format!(
            "  resultado: {} · código {exit_code:?} · {seconds:.3} s{}",
            status.name(),
            note.as_ref().map(|n| format!(" · {n}")).unwrap_or_default()
        ));
        println!("{} ({seconds:.1} s)", human(status));
        self.outcomes.push(Outcome {
            index,
            id: step.id,
            title: step.title,
            kind: step.kind,
            command,
            status,
            exit_code,
            seconds,
            stdout: Some(stdout_name),
            stderr: Some(stderr_name),
            note,
        });
        let last = self.outcomes.len() - 1;
        &mut self.outcomes[last]
    }

    /// Lanza el proceso con la salida a ficheros y espera a que acabe o venza el límite.
    fn execute(
        &mut self,
        step: &mut Step,
        stdout_name: &str,
        stderr_name: &str,
        started: Instant,
    ) -> (Status, Option<i32>, Option<String>) {
        let files = File::create(self.dir.join(stdout_name))
            .and_then(|out| File::create(self.dir.join(stderr_name)).map(|err| (out, err)));
        let (out, err) = match files {
            Ok(files) => files,
            Err(error) => {
                return (
                    Status::Failed,
                    None,
                    Some(format!("no se pudo crear el log: {error}")),
                );
            }
        };
        let spawned = step
            .command
            .stdin(Stdio::null())
            .stdout(Stdio::from(out))
            .stderr(Stdio::from(err))
            .spawn();
        let mut child = match spawned {
            Ok(child) => child,
            Err(error) => {
                // Un dato del entorno que falta no es un fallo: se anota y se sigue.
                let status = if step.kind == Kind::Info {
                    Status::Unavailable
                } else {
                    Status::Failed
                };
                return (status, None, Some(format!("no se pudo lanzar: {error}")));
            }
        };
        self.log(&format!("  pid {}", child.id()));
        loop {
            match child.try_wait() {
                Ok(Some(exit)) => {
                    let status = match (exit.success(), step.kind) {
                        (true, _) => Status::Passed,
                        (false, Kind::Info) => Status::Unavailable,
                        (false, _) => Status::Failed,
                    };
                    let note = exit
                        .code()
                        .is_none()
                        .then(|| format!("terminó sin código: {exit}"));
                    return (status, exit.code(), note);
                }
                Ok(None) if started.elapsed() > step.timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let note = format!("superó el límite de {} s", step.timeout.as_secs());
                    return (Status::TimedOut, None, Some(note));
                }
                // Sondeo espaciado: el proceso auditor duerme y no compite con el benchmark.
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(error) => {
                    return (
                        Status::Failed,
                        None,
                        Some(format!("no se pudo esperar: {error}")),
                    );
                }
            }
        }
    }

    /// Lee la salida estándar que dejó un paso.
    pub fn stdout_of(&self, outcome_index: usize) -> Option<String> {
        let outcome = self.outcomes.get(outcome_index)?;
        std::fs::read_to_string(self.dir.join(outcome.stdout.as_ref()?)).ok()
    }
}

/// Texto de un estado para la pantalla y el resumen.
pub fn human(status: Status) -> &'static str {
    match status {
        Status::Passed => "ok",
        Status::Failed => "FALLO",
        Status::TimedOut => "TIEMPO AGOTADO",
        Status::Skipped => "saltado",
        Status::Unavailable => "no disponible",
    }
}
