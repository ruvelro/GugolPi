//! Definición de argumentos con clap.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use gugolpi_core::{Mode, Threads};

/// GugolPi: benchmark de CPU con los algoritmos de SuperPi y wPrime, y primos propios.
#[derive(Debug, Parser)]
#[command(name = "gugolpi", version, about, long_about = None, propagate_version = true)]
pub struct Cli {
    /// Opciones comunes a todos los comandos.
    #[command(flatten)]
    pub global: GlobalArgs,

    /// Comando a ejecutar.
    #[command(subcommand)]
    pub command: Command,
}

/// Opciones comunes.
#[derive(Debug, Args)]
pub struct GlobalArgs {
    /// Imprime el resultado en JSON por stdout en vez del resumen legible.
    #[arg(long, global = true)]
    pub json: bool,

    /// No muestra progreso ni resumen (útil con --json o --out).
    #[arg(long, short, global = true)]
    pub quiet: bool,

    /// Directorio donde guardar un fichero JSON por run.
    #[arg(long, global = true, value_name = "DIR")]
    pub out: Option<PathBuf>,

    /// Escribe trazas de depuración por stderr: argumentos, rutas, procesos lanzados y
    /// cotejos. También se activa con la variable de entorno `GUGOLPI_DEBUG=1`.
    #[arg(long, global = true)]
    pub debug: bool,
}

/// Subcomandos.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Dígitos de Pi por Gauss–Legendre (compatible con SuperPi 16K–32M).
    Pi(PiArgs),
    /// Raíces cuadradas de 1..N por Newton (compatible con wPrime 32M / 1024M).
    Radical(RadicalArgs),
    /// Primos hasta N por criba segmentada (propio de GugolPi: 100M, 1G, 10G).
    Zeta(ZetaArgs),
    /// Ejecuta una suite: un preset (classic, trio, full) o un fichero TOML.
    Suite(SuiteArgs),
    /// Ficha del sistema.
    Sysinfo(SysinfoArgs),
    /// Compara ficheros de resultado.
    Compare(CompareArgs),
    /// Modo clásico: ejecuta ocultos los binarios originales (Super PI Mod 1.5 XS, wPrime 1.55)
    /// y da la cifra que ellos mismos calculan. Sin programa, los lista y comprueba sus hashes.
    Classic(ClassicArgs),
    /// Modo nativo experimental: núcleos en C++ que buscan parecerse a los originales. No
    /// puntúa ni se mezcla con los módulos Pi, Radical y Zeta.
    Native(NativeArgs),
}

/// Opciones compartidas por los módulos de benchmark.
// Son interruptores de línea de órdenes independientes; un enum por cada uno no los haría más
// claros.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Modo de ejecución.
    #[arg(long, default_value = "single", value_parser = parse_mode)]
    pub mode: Mode,

    /// Hilos en modo multi: `auto` (CPU lógicas), `physical` (núcleos físicos) o un número.
    #[arg(long, default_value = "auto", value_parser = parse_threads)]
    pub threads: Threads,

    /// Pide fijar cada hilo a un núcleo. El resultado dice si el sistema lo concedió
    /// (`affinity_applied`); macOS no lo permite.
    #[arg(long)]
    pub affinity: bool,

    /// Eleva la prioridad de los hilos de cálculo. Reduce el ruido de otros procesos sin alterar
    /// la carga; nunca es el valor por defecto.
    #[arg(long)]
    pub high_priority: bool,

    /// Ejecuta el test una vez más al principio, sin medir ni guardar, para calentar cachés y
    /// frecuencia antes de las repeticiones que cuentan.
    #[arg(long)]
    pub warmup: bool,

    /// Repite cada run N veces e informa mejor, media y desviación.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    pub repeat: u32,

    /// Barrido de escalado: ejecuta con 1, 2, 4 … hilos hasta las CPU lógicas y muestra el
    /// speedup. Ignora --mode y --threads.
    #[arg(long)]
    pub scaling: bool,
}

/// Argumentos de `gugolpi pi`.
#[derive(Debug, Args)]
pub struct PiArgs {
    /// Tamaño: `16K`, `32K`, … `1M`, … `32M` (oficiales, como SuperPi).
    #[arg(long, default_value = "1M")]
    pub size: String,

    /// Guarda los dígitos calculados en este fichero (fuera del tiempo medido).
    #[arg(long, value_name = "FICHERO")]
    pub save_digits: Option<PathBuf>,

    /// Opciones comunes de ejecución. En modo multi cada hilo es una instancia independiente.
    #[command(flatten)]
    pub run: RunArgs,
}

/// Argumentos de `gugolpi radical`.
#[derive(Debug, Args)]
pub struct RadicalArgs {
    /// Tamaño: `32M`, `1024M` (oficiales), `128M`, `4096M` o un N libre.
    #[arg(long, default_value = "32M")]
    pub size: String,

    /// Reparto estático (rango contiguo por hilo) en vez de la cola dinámica. No puntúa.
    #[arg(long = "static")]
    pub static_split: bool,

    /// Opciones comunes de ejecución.
    #[command(flatten)]
    pub run: RunArgs,
}

/// Argumentos de `gugolpi zeta`.
#[derive(Debug, Args)]
pub struct ZetaArgs {
    /// Tamaño: `1G`, `10G`, `100G` (oficiales), `100M` o un N libre.
    #[arg(long, default_value = "10G")]
    pub size: String,

    /// Opciones comunes de ejecución.
    #[command(flatten)]
    pub run: RunArgs,
}

/// Argumentos de `gugolpi suite`.
#[derive(Debug, Args)]
pub struct SuiteArgs {
    /// Nombre de un preset (`classic`, `trio`, `full`) o ruta a un fichero TOML.
    pub suite: String,

    /// Repeticiones de cada test (sobrescribe el valor del fichero).
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub repeat: Option<u32>,

    /// Sólo muestra el plan de la suite, sin ejecutar nada.
    #[arg(long)]
    pub dry_run: bool,

    /// Ejecuta cada test una vez más al principio, sin medir, antes de las repeticiones.
    #[arg(long)]
    pub warmup: bool,
}

/// Argumentos de `gugolpi sysinfo`.
#[derive(Debug, Args)]
pub struct SysinfoArgs {}

/// Argumentos de `gugolpi compare`.
#[derive(Debug, Args)]
pub struct CompareArgs {
    /// Ficheros JSON de resultado o directorios que los contengan.
    #[arg(required = true, value_name = "FICHERO")]
    pub inputs: Vec<PathBuf>,

    /// Salida en CSV.
    #[arg(long)]
    pub csv: bool,

    /// Incluye runs no oficiales (tamaños libres, opciones que alteran la carga).
    #[arg(long)]
    pub include_unofficial: bool,
}

/// Argumentos de `gugolpi classic`.
#[derive(Debug, Args)]
pub struct ClassicArgs {
    /// Programa original a ejecutar. Sin indicar, lista los incluidos y comprueba sus hashes.
    #[arg(value_enum)]
    pub program: Option<ClassicTest>,

    /// Test, con el nombre del original (Super PI: `16K`…`32M`; wPrime: `32M`, `1024M`). Sin
    /// indicar, el de referencia de cada uno: Super PI 1M y wPrime 32M.
    #[arg(long, requires = "program")]
    pub size: Option<String>,

    /// Hilos de wPrime; sin indicar, tantos como CPU lógicas. Super PI es de un solo hilo.
    #[arg(long, requires = "program", value_parser = clap::value_parser!(u32).range(1..=4096))]
    pub threads: Option<u32>,

    /// Muestra la ventana del programa. Por defecto corre en un escritorio aparte que no se ve.
    #[arg(long, requires = "program")]
    pub show: bool,

    /// Segundos máximos que se espera al cálculo.
    #[arg(long, requires = "program", value_name = "SEGUNDOS", default_value_t = gugolpi_classic::DEFAULT_TIMEOUT.as_secs())]
    pub timeout: u64,

    /// Directorio de los binarios originales. Por defecto, `third_party/classic` en el
    /// directorio actual o `classic` junto al ejecutable.
    #[arg(long, value_name = "DIR")]
    pub dir: Option<PathBuf>,
}

/// Programas originales del modo clásico.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ClassicTest {
    /// Super PI Mod 1.5 XS.
    Superpi,
    /// wPrime 1.55.
    Wprime,
}

/// Argumentos de `gugolpi native`.
#[derive(Debug, Args)]
pub struct NativeArgs {
    /// Test nativo.
    #[arg(value_enum)]
    pub test: NativeTest,

    /// Tamaño con el nombre del original (Pi: `16K`…`32M`; wPrime: `32M`, `1024M`) o un N
    /// libre. Sin indicar, el de referencia de cada test: Pi 1M y wPrime 32M.
    #[arg(long)]
    pub size: Option<String>,

    /// Hilos de wPrime; sin indicar, tantos como CPU lógicas. Pi es de un solo hilo.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=4096))]
    pub threads: Option<u32>,

    /// Guarda los dígitos de Pi en este fichero (fuera del tiempo medido).
    #[arg(long, value_name = "FICHERO")]
    pub save_digits: Option<PathBuf>,

    /// Ruta de `gugolpi-native`. Por defecto se busca en `GUGOLPI_NATIVE`, junto al ejecutable
    /// y en `native/build`.
    #[arg(long, value_name = "FICHERO")]
    pub helper: Option<PathBuf>,
}

/// Tests del modo nativo experimental.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum NativeTest {
    /// Dígitos de Pi por AGM y FFT sobre las rutinas de T. Ooura, como Super PI.
    Pi,
    /// Raíces cuadradas de 1..N por Newton, como wPrime.
    Wprime,
}

impl NativeTest {
    /// Nombre del test tal como lo entiende `gugolpi-native`.
    pub fn helper_name(self) -> &'static str {
        match self {
            NativeTest::Pi => "pi",
            NativeTest::Wprime => "wprime",
        }
    }
}

fn parse_mode(text: &str) -> Result<Mode, String> {
    text.parse().map_err(|e: gugolpi_core::Error| e.to_string())
}

fn parse_threads(text: &str) -> Result<Threads, String> {
    text.parse().map_err(|e: gugolpi_core::Error| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_definition_is_consistent() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
