//! Trazas de depuración de la CLI.
//!
//! Se activan con `--debug` o con la variable de entorno `GUGOLPI_DEBUG` (cualquier valor que
//! no sea vacío ni `0`). Van siempre por stderr, con el tiempo transcurrido desde el arranque,
//! para no mezclarse con el resultado ni con `--json`.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// Variable de entorno que activa las trazas sin tocar la línea de órdenes.
pub const ENV: &str = "GUGOLPI_DEBUG";

static ENABLED: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Instant> = OnceLock::new();

/// Fija si hay trazas y pone a cero su reloj. Se llama una vez, al arrancar.
pub fn init(flag: bool) {
    let from_env = std::env::var_os(ENV).is_some_and(|value| !value.is_empty() && value != "0");
    ENABLED.store(flag || from_env, Ordering::Relaxed);
    START.get_or_init(Instant::now);
}

/// Indica si las trazas están activas.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Escribe una traza. Se usa a través de la macro [`debug!`](crate::debug!).
pub fn log(message: std::fmt::Arguments<'_>) {
    if enabled() {
        let elapsed = START.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!("[debug {elapsed:>9.3}] {message}");
    }
}

/// Escribe una traza de depuración con la sintaxis de `format!`.
#[macro_export]
macro_rules! debug {
    ($($arg:tt)*) => {
        $crate::debug::log(format_args!($($arg)*))
    };
}
