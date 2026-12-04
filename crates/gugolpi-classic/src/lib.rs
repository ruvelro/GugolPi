//! Modo clásico: ejecuta los binarios originales y devuelve la cifra que ellos mismos dan.
//!
//! Super PI Mod 1.5 XS y wPrime 1.55 son programas de ventana sin línea de órdenes. Este crate
//! los lanza en un escritorio de Windows aparte, que no se muestra, los maneja con los mismos
//! mensajes que enviaría un usuario y lee el resultado que calculan y cronometran ellos
//! (ADR-0010). El binario no se modifica: se comprueba su SHA-256 y se ejecuta una copia en un
//! directorio temporal.
//!
//! Sólo funciona en Windows; en otros sistemas [`run`] devuelve [`Error::Unsupported`]. Todo el
//! `unsafe` del modo clásico está en el módulo privado `win`.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::float_cmp
    )
)]

#[cfg(windows)]
mod driver;
mod report;
#[cfg(windows)]
#[allow(unsafe_code)]
mod win;

use std::path::Path;
use std::time::Duration;

use gugolpi_core::CancelToken;
use gugolpi_core::classic::ClassicProgram;

pub use report::{ClassicLoop, ClassicRun, Verification};

/// Identificador de Super PI en el catálogo de `gugolpi_core::classic`.
pub const SUPERPI: &str = "superpi";

/// Identificador de wPrime en el catálogo de `gugolpi_core::classic`.
pub const WPRIME: &str = "wprime";

/// Tiempo máximo por defecto para un cálculo.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);

/// Qué ejecutar y cómo.
#[derive(Clone, Debug)]
pub struct Request<'a> {
    /// Programa del catálogo.
    pub program: &'a ClassicProgram,
    /// Directorio de los binarios originales (el que contiene el subdirectorio del programa).
    pub dir: &'a Path,
    /// Test, con el nombre del original (`1M`, `32M`, `1024M`).
    pub test: &'a str,
    /// Hilos de wPrime; `None` usa tantos como CPU lógicas. Super PI no los admite.
    pub threads: Option<u32>,
    /// Muestra la ventana del programa en vez de ocultarla en otro escritorio.
    pub show: bool,
    /// Tiempo máximo del cálculo.
    pub timeout: Duration,
    /// Señal para cancelar: al activarla se termina el programa y [`run`] devuelve
    /// [`Error::Cancelled`].
    pub cancel: &'a CancelToken,
}

/// Error del modo clásico.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Esta máquina no puede ejecutar los originales.
    #[error("el modo clásico necesita Windows: los originales son programas de Windows para x86")]
    Unsupported,

    /// El programa no tiene lanzador.
    #[error("no hay lanzador para el programa «{0}»")]
    UnknownProgram(String),

    /// El programa no ofrece ese test.
    #[error("{program} no tiene el test «{test}»; tiene {available}")]
    UnknownTest {
        /// Nombre del programa.
        program: String,
        /// Test pedido.
        test: String,
        /// Tests que sí ofrece.
        available: String,
    },

    /// La opción no se aplica a ese programa.
    #[error("{0}")]
    InvalidOption(String),

    /// El binario no está o no es el original.
    #[error("{path} no es el binario original ({reason}); no se ejecuta")]
    Binary {
        /// Ruta comprobada.
        path: String,
        /// Qué le pasa.
        reason: String,
    },

    /// Error de entrada/salida.
    #[error("no se pudo acceder a {path}: {source}")]
    Io {
        /// Ruta afectada.
        path: String,
        /// Causa.
        #[source]
        source: std::io::Error,
    },

    /// Una llamada a la API de Windows falló.
    #[error("{call} falló con el código {code} de Windows")]
    Windows {
        /// Función que falló.
        call: &'static str,
        /// Código de `GetLastError`.
        code: u32,
    },

    /// El programa no hizo a tiempo lo que se esperaba.
    #[error("se agotó el tiempo ({seconds} s) esperando {what}")]
    Timeout {
        /// Qué se esperaba.
        what: &'static str,
        /// Segundos de espera.
        seconds: u64,
    },

    /// Se canceló con la señal de la petición.
    #[error("ejecución cancelada")]
    Cancelled,

    /// El programa terminó antes de dar el resultado.
    #[error("el programa terminó con el código {code} mientras se esperaba {what}")]
    Exited {
        /// Qué se esperaba.
        what: &'static str,
        /// Código de salida.
        code: u32,
    },

    /// El programa mostró un diálogo que no es parte del cálculo.
    #[error("el programa mostró el aviso «{title}»: {text}")]
    Program {
        /// Título del diálogo.
        title: String,
        /// Texto del diálogo.
        text: String,
    },

    /// La ventana o la salida del programa no son las del original conocido.
    #[error("el programa no se comportó como el original: {0}")]
    Unexpected(String),

    /// El hilo que maneja el programa terminó de forma anómala.
    #[error("el hilo del modo clásico terminó de forma inesperada")]
    Internal,
}

/// Resultado del modo clásico.
pub type Result<T> = std::result::Result<T, Error>;

/// Comprueba que la petición tiene sentido antes de lanzar nada.
fn validate(request: &Request<'_>) -> Result<()> {
    let program = request.program;
    if program.id != SUPERPI && program.id != WPRIME {
        return Err(Error::UnknownProgram(program.id.clone()));
    }
    if !program.tests.iter().any(|t| t == request.test) {
        return Err(Error::UnknownTest {
            program: program.name.clone(),
            test: request.test.to_owned(),
            available: program.tests.join(", "),
        });
    }
    if program.id == SUPERPI && request.threads.is_some() {
        return Err(Error::InvalidOption(
            "Super PI es de un solo hilo: no admite un número de hilos".to_owned(),
        ));
    }
    Ok(())
}

/// Ejecuta un test de un programa original y devuelve su resultado.
///
/// `trace` recibe líneas de depuración: lo que se va haciendo y lo que escribe el programa.
pub fn run(request: &Request<'_>, trace: &mut (dyn FnMut(&str) + Send)) -> Result<ClassicRun> {
    validate(request)?;
    run_validated(request, trace)
}

#[cfg(windows)]
fn run_validated(
    request: &Request<'_>,
    trace: &mut (dyn FnMut(&str) + Send),
) -> Result<ClassicRun> {
    // Las ventanas sólo se pueden manejar desde un hilo unido a su mismo escritorio, y un hilo
    // sólo puede cambiar de escritorio si aún no tiene ventanas: se usa uno nuevo.
    std::thread::scope(|scope| {
        scope
            .spawn(|| driver::run(request, trace))
            .join()
            .map_err(|_| Error::Internal)?
    })
}

#[cfg(not(windows))]
fn run_validated(
    _request: &Request<'_>,
    _trace: &mut (dyn FnMut(&str) + Send),
) -> Result<ClassicRun> {
    Err(Error::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gugolpi_core::classic;

    fn request<'a>(
        program: &'a ClassicProgram,
        test: &'a str,
        cancel: &'a CancelToken,
    ) -> Request<'a> {
        Request {
            program,
            dir: Path::new("no-existe"),
            test,
            threads: None,
            show: false,
            timeout: DEFAULT_TIMEOUT,
            cancel,
        }
    }

    #[test]
    fn requests_are_validated_before_launching() {
        let superpi = classic::program(SUPERPI).expect("superpi");
        let wprime = classic::program(WPRIME).expect("wprime");
        let cancel = CancelToken::new();
        let request = |program, test| request(program, test, &cancel);
        assert!(matches!(
            validate(&request(superpi, "3M")),
            Err(Error::UnknownTest { .. })
        ));
        assert!(matches!(
            validate(&request(wprime, "1M")),
            Err(Error::UnknownTest { .. })
        ));
        let mut threaded = request(superpi, "1M");
        threaded.threads = Some(4);
        assert!(matches!(validate(&threaded), Err(Error::InvalidOption(_))));
        assert!(validate(&request(superpi, "32M")).is_ok());
        assert!(validate(&request(wprime, "1024M")).is_ok());
    }

    #[cfg(not(windows))]
    #[test]
    fn other_systems_report_unsupported() {
        let superpi = classic::program(SUPERPI).expect("superpi");
        let cancel = CancelToken::new();
        let result = run(&request(superpi, "1M", &cancel), &mut |_| {});
        assert!(matches!(result, Err(Error::Unsupported)));
    }
}
