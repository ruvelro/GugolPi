//! `cargo xtask audit`: lo prueba todo y deja un paquete con los resultados.
//!
//! Orden: datos del entorno, comprobaciones del código (formato, clippy, tests), compilación
//! (CLI en release y núcleos nativos), ejecución de cada benchmark con `--debug` y, en Windows
//! y si se pide, exploración de los binarios originales. Nada se detiene por un fallo: cada
//! paso deja su salida en `logs/` y el resumen dice qué pasó.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::native_build;
use crate::report::{self, Benchmark};
use crate::runner::{Kind, Runner, Status, Step};

/// Límite de un paso informativo.
const INFO_TIMEOUT: Duration = Duration::from_secs(60);
/// Límite de una comprobación o compilación (la primera descarga y compila dependencias).
const BUILD_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// Límite de un benchmark: una máquina lenta puede tardar mucho en 32M o 1024M.
const RUN_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);
/// Límite de la exploración de un binario original.
const PROBE_TIMEOUT: Duration = Duration::from_secs(180);

/// Código de salida de la CLI cuando no hay memoria para el test.
const EXIT_INSUFFICIENT_RESOURCES: i32 = 3;

/// Tamaños de Super PI, de menor a mayor.
const PI_SIZES: [&str; 12] = [
    "16K", "32K", "64K", "128K", "256K", "512K", "1M", "2M", "4M", "8M", "16M", "32M",
];
/// Tamaños de Pi de la auditoría rápida.
const PI_SIZES_QUICK: [&str; 3] = ["16K", "256K", "1M"];

/// Motor de los núcleos nativos experimentales.
const NATIVE: &str = "nativo";
/// Motor de los binarios originales.
const CLASSIC: &str = "clásico";

/// Opciones de la auditoría.
#[derive(Debug, Default)]
// Son interruptores de línea de órdenes independientes.
#[allow(clippy::struct_excessive_bools)]
pub struct Options {
    /// Sólo los tamaños pequeños: un par de minutos en vez de la batería completa.
    pub quick: bool,
    /// Incluye la GUI de Tauri en clippy y en los tests (necesita sus dependencias).
    pub gui: bool,
    /// En Windows, abre los binarios originales y vuelca el árbol de su ventana.
    pub probe_classic: bool,
    /// Repite en pantalla lo que se apunta en `audit.log`.
    pub verbose: bool,
    /// Directorio donde dejar los resultados; por defecto, `audit-results`.
    pub out: Option<PathBuf>,
}

/// Un benchmark de la batería.
struct Plan {
    id: String,
    label: String,
    engine: &'static str,
    args: Vec<String>,
    /// Necesita `gugolpi-native` compilado.
    native: bool,
    /// Ejecuta un binario original: sólo en Windows.
    classic: bool,
}

fn plan(id: &str, label: &str, engine: &'static str, args: &[&str]) -> Plan {
    Plan {
        id: id.to_owned(),
        label: label.to_owned(),
        engine,
        args: args.iter().map(|&arg| arg.to_owned()).collect(),
        native: engine == NATIVE,
        classic: engine == CLASSIC,
    }
}

/// Batería de benchmarks: cada módulo oficial, cada núcleo nativo y cada binario original en
/// sus tamaños.
fn plans(quick: bool) -> Vec<Plan> {
    let pi_sizes: &[&str] = if quick { &PI_SIZES_QUICK } else { &PI_SIZES };
    let mut all = Vec::new();
    for size in pi_sizes {
        let id = format!("pi-{}", size.to_lowercase());
        all.push(plan(
            &id,
            &format!("Pi {size}"),
            "gugolpi",
            &["pi", "--size", size],
        ));
    }
    all.push(plan(
        "radical-32m",
        "Radical 32M 1 hilo",
        "gugolpi",
        &["radical", "--size", "32M"],
    ));
    all.push(plan(
        "radical-32m-multi",
        "Radical 32M multi",
        "gugolpi",
        &["radical", "--size", "32M", "--mode", "multi"],
    ));
    all.push(plan(
        "zeta-1g-multi",
        "Zeta 1G multi",
        "gugolpi",
        &["zeta", "--size", "1G", "--mode", "multi"],
    ));
    if !quick {
        all.push(plan(
            "pi-1m-multi",
            "Pi 1M instancias",
            "gugolpi",
            &["pi", "--size", "1M", "--mode", "multi"],
        ));
        all.push(plan(
            "radical-1024m-multi",
            "Radical 1024M multi",
            "gugolpi",
            &["radical", "--size", "1024M", "--mode", "multi"],
        ));
        all.push(plan(
            "zeta-1g",
            "Zeta 1G 1 hilo",
            "gugolpi",
            &["zeta", "--size", "1G"],
        ));
        all.push(plan(
            "zeta-10g",
            "Zeta 10G 1 hilo",
            "gugolpi",
            &["zeta", "--size", "10G"],
        ));
        all.push(plan(
            "zeta-10g-multi",
            "Zeta 10G multi",
            "gugolpi",
            &["zeta", "--size", "10G", "--mode", "multi"],
        ));
    }
    all.extend(replica_plans("native", NATIVE, "Pi", "pi", pi_sizes, quick));
    all.extend(replica_plans(
        "classic", CLASSIC, "Super PI", "superpi", pi_sizes, quick,
    ));
    all
}

/// Los planes de un modo que replica a los originales (nativo o clásico): el test de pi en
/// los mismos tamaños que Pi y wPrime 32M con un hilo y con todos; 1024M sólo en la completa.
fn replica_plans(
    command: &str,
    mode: &'static str,
    pi_label: &str,
    pi_test: &str,
    pi_sizes: &[&str],
    quick: bool,
) -> Vec<Plan> {
    let mut all = Vec::new();
    for size in pi_sizes {
        all.push(plan(
            &format!("{command}-{pi_test}-{}", size.to_lowercase()),
            &format!("{pi_label} {size}"),
            mode,
            &[command, pi_test, "--size", size],
        ));
    }
    all.push(plan(
        &format!("{command}-wprime-32m-1t"),
        "wPrime 32M 1 hilo",
        mode,
        &[command, "wprime", "--size", "32M", "--threads", "1"],
    ));
    all.push(plan(
        &format!("{command}-wprime-32m"),
        "wPrime 32M multi",
        mode,
        &[command, "wprime", "--size", "32M"],
    ));
    if !quick {
        all.push(plan(
            &format!("{command}-wprime-1024m"),
            "wPrime 1024M multi",
            mode,
            &[command, "wprime", "--size", "1024M"],
        ));
    }
    all
}

fn step(id: &str, title: &str, kind: Kind, command: Command) -> Step {
    let timeout = match kind {
        Kind::Info => INFO_TIMEOUT,
        Kind::Check | Kind::Build => BUILD_TIMEOUT,
        Kind::Run => RUN_TIMEOUT,
        Kind::Probe => PROBE_TIMEOUT,
    };
    Step {
        id: id.to_owned(),
        title: title.to_owned(),
        kind,
        command,
        timeout,
    }
}

fn command(root: &Path, program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(root);
    command
}

/// `cargo` con el que se lanzó `xtask`, o el del PATH.
fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned())
}

/// Datos del entorno: versiones de las herramientas y estado del repositorio.
fn environment(runner: &mut Runner, root: &Path) {
    let cargo = cargo();
    let mut tools: Vec<(&str, &str, &str, Vec<&str>)> = vec![
        ("rustc", "Versión de rustc", "rustc", vec!["-vV"]),
        ("cargo", "Versión de cargo", &cargo, vec!["-vV"]),
        (
            "git-commit",
            "Commit del repositorio",
            "git",
            vec!["log", "-1", "--format=%H %cI %s"],
        ),
        (
            "git-status",
            "Cambios sin commitear",
            "git",
            vec!["status", "--short"],
        ),
    ];
    if cfg!(windows) {
        tools.push(("os", "Versión de Windows", "cmd", vec!["/c", "ver"]));
        tools.push(("cl", "Compilador MSVC en el PATH", "cl", vec![]));
    } else {
        tools.push(("os", "Sistema operativo", "uname", vec!["-a"]));
        tools.push(("cc", "Compilador de C", "cc", vec!["--version"]));
        tools.push(("cxx", "Compilador de C++", "c++", vec!["--version"]));
        tools.push(("make", "Versión de make", "make", vec!["--version"]));
    }
    for (id, title, program, args) in tools {
        runner.run(step(id, title, Kind::Info, command(root, program, &args)));
    }
}

/// Comprobaciones del código y compilación de la CLI.
fn checks(runner: &mut Runner, root: &Path, gui: bool) {
    let cargo = cargo();
    let scope: &[&str] = if gui {
        &["--workspace"]
    } else {
        &["-p", "gugolpi-core", "-p", "gugolpi-cli", "-p", "xtask"]
    };
    let fmt = command(root, &cargo, &["fmt", "--all", "--check"]);
    runner.run(step("fmt", "Formato (cargo fmt --check)", Kind::Check, fmt));

    let mut clippy = command(root, &cargo, &["clippy"]);
    clippy.args(scope);
    clippy.args(["--all-targets", "--all-features", "--", "-D", "warnings"]);
    runner.run(step("clippy", "Clippy sin avisos", Kind::Check, clippy));

    let mut test = command(root, &cargo, &["test"]);
    test.args(scope).arg("--all-features");
    runner.run(step("test", "Tests (cargo test)", Kind::Check, test));

    let build = command(root, &cargo, &["build", "--release", "-p", "gugolpi-cli"]);
    runner.run(step(
        "build-cli",
        "Compilar la CLI en release",
        Kind::Build,
        build,
    ));
}

/// Compila los núcleos nativos: con `make` donde lo hay (el camino documentado) y, si no, con
/// el compilador que localice el crate `cc`. Devuelve si quedó el ejecutable.
fn build_native(runner: &mut Runner, root: &Path) -> bool {
    let has_make = !cfg!(windows)
        && runner
            .outcomes
            .iter()
            .any(|outcome| outcome.id == "make" && outcome.status == Status::Passed);
    if has_make {
        let make = command(root, "make", &["-C", "native", "clean"]);
        runner.run(step(
            "native-clean",
            "Limpiar native/build",
            Kind::Build,
            make,
        ));
        let make = command(root, "make", &["-C", "native"]);
        runner.run(step(
            "native-make",
            "Compilar los núcleos nativos (make)",
            Kind::Build,
            make,
        ));
    } else {
        match native_build::commands(root) {
            Ok(commands) => {
                for (id, command) in commands {
                    let title = format!("Compilar los núcleos nativos ({id})");
                    let outcome = runner.run(step(&id, &title, Kind::Build, command));
                    if outcome.status != Status::Passed {
                        break;
                    }
                }
            }
            Err(error) => {
                let reason = format!("{error:#}");
                runner.skip(
                    "native-build",
                    "Compilar los núcleos nativos",
                    Kind::Build,
                    &reason,
                );
            }
        }
    }
    native_build::helper_path(root).is_file()
}

/// Ejecuta la batería de benchmarks y recoge sus cifras.
fn benchmarks(
    runner: &mut Runner,
    root: &Path,
    gugolpi: &Path,
    has_native: bool,
    quick: bool,
) -> Vec<Benchmark> {
    let mut results = Vec::new();
    for plan in plans(quick) {
        let title = format!("{} ({})", plan.label, plan.engine);
        if plan.native && !has_native {
            let reason = "gugolpi-native no está compilado";
            runner.skip(&plan.id, &title, Kind::Run, reason);
            continue;
        }
        if plan.classic && !cfg!(windows) {
            runner.skip(&plan.id, &title, Kind::Run, "sólo en Windows");
            continue;
        }
        let mut run = Command::new(gugolpi);
        run.current_dir(root)
            .args(&plan.args)
            .args(["--json", "--quiet", "--debug"]);
        let outcome = runner.run(step(&plan.id, &title, Kind::Run, run));
        if outcome.exit_code == Some(EXIT_INSUFFICIENT_RESOURCES) {
            outcome.status = Status::Skipped;
            outcome.note = Some("memoria insuficiente para este tamaño".to_owned());
        }
        let index = outcome.index - 1;
        let status = outcome.status;
        let stdout = runner.stdout_of(index).unwrap_or_default();
        results.push(Benchmark::from_output(
            &plan.label,
            plan.engine,
            status,
            &stdout,
        ));
    }
    results
}

/// Comandos de la CLI que no son benchmarks, y los núcleos nativos lanzados a mano.
fn commands(runner: &mut Runner, root: &Path, gugolpi: &Path, has_native: bool) {
    let cli: [(&str, &str, &[&str]); 4] = [
        (
            "sysinfo",
            "Ficha del sistema",
            &["sysinfo", "--json", "--debug"],
        ),
        (
            "classic",
            "Binarios originales intactos",
            &["classic", "--json", "--debug"],
        ),
        (
            "suite-plan",
            "Plan de la suite full",
            &["suite", "full", "--dry-run", "--debug"],
        ),
        ("version", "Versión de la CLI", &["--version"]),
    ];
    for (id, title, args) in cli {
        let mut run = Command::new(gugolpi);
        run.current_dir(root).args(args);
        runner.run(step(id, title, Kind::Run, run));
    }
    let helper = native_build::helper_path(root);
    let direct: [(&str, &str, &[&str]); 2] = [
        (
            "helper-pi",
            "gugolpi-native pi 16K a mano",
            &["pi", "--size", "16K", "--debug"],
        ),
        (
            "helper-wprime",
            "gugolpi-native wprime 32M a mano",
            &["wprime", "--size", "32M", "--debug"],
        ),
    ];
    for (id, title, args) in direct {
        if has_native {
            let mut run = Command::new(&helper);
            run.current_dir(root).args(args);
            runner.run(step(id, title, Kind::Run, run));
        } else {
            runner.skip(id, title, Kind::Run, "gugolpi-native no está compilado");
        }
    }
}

/// En Windows, abre cada binario original y vuelca el árbol de controles de su ventana: es lo
/// que hace falta para escribir el lanzador oculto del modo clásico.
fn probe_classic(runner: &mut Runner, root: &Path, requested: bool) {
    let programs = [
        (
            "probe-superpi",
            "third_party/classic/superpi-mod-1.5-xs/super_pi_mod.exe",
        ),
        ("probe-wprime", "third_party/classic/wprime-1.55/wPrime.exe"),
    ];
    for (id, exe) in programs {
        let title = format!("Explorar la ventana de {exe}");
        if !cfg!(windows) {
            runner.skip(id, &title, Kind::Probe, "sólo en Windows");
        } else if !requested {
            runner.skip(id, &title, Kind::Probe, "se pide con --probe-classic");
        } else {
            let mut probe = Command::new("powershell");
            probe.current_dir(root).args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                "tools/probe_classic.ps1",
                "-Exe",
                exe,
            ]);
            runner.run(step(id, &title, Kind::Probe, probe));
        }
    }
}

/// Ejecuta la auditoría completa. Devuelve si todo pasó.
pub fn run(root: &Path, options: &Options) -> anyhow::Result<bool> {
    let started = std::time::SystemTime::now();
    let stamp = report::utc_stamp(started);
    let name = format!(
        "gugolpi-audit-{}-{}-{}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        stamp.compact
    );
    let parent = options
        .out
        .clone()
        .unwrap_or_else(|| root.join("audit-results"));
    let dir = parent.join(&name);
    let mut runner = Runner::new(&dir, options.verbose)?;
    let profile = if options.quick { "quick" } else { "full" };
    println!("Auditoría de GugolPi ({profile}) → {}", dir.display());
    runner.log(&format!(
        "auditoría {profile} · {} · opciones {options:?}",
        stamp.iso
    ));
    runner.log(&format!("raíz del repositorio: {}", root.display()));

    environment(&mut runner, root);
    checks(&mut runner, root, options.gui);
    let has_native = build_native(&mut runner, root);

    let exe = if cfg!(windows) {
        "gugolpi.exe"
    } else {
        "gugolpi"
    };
    let gugolpi = root.join("target").join("release").join(exe);
    let benchmarks = if gugolpi.is_file() {
        commands(&mut runner, root, &gugolpi, has_native);
        benchmarks(&mut runner, root, &gugolpi, has_native, options.quick)
    } else {
        let reason = "la CLI no se compiló";
        runner.skip(
            "benchmarks",
            "Benchmarks y comandos de la CLI",
            Kind::Run,
            reason,
        );
        Vec::new()
    };
    probe_classic(&mut runner, root, options.probe_classic);

    let failures = runner
        .outcomes
        .iter()
        .filter(|o| o.status.is_failure())
        .count();
    runner.log(&format!(
        "fin: {} pasos, {failures} fallos",
        runner.outcomes.len()
    ));
    report::write(&runner, profile, &stamp, &benchmarks)?;
    let archive = report::archive(&parent, &name);

    println!();
    println!(
        "{} pasos · {failures} fallos · {:.0} s",
        runner.outcomes.len(),
        runner.elapsed()
    );
    match archive {
        Ok(path) => println!("Resultados: {}", path.display()),
        Err(error) => println!(
            "No se pudo comprimir ({error:#}); los resultados están en {}",
            dir.display()
        ),
    }
    Ok(failures == 0)
}
