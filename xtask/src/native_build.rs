//! Compila los núcleos nativos (`native/`) con el compilador de C/C++ del sistema.
//!
//! Hace lo mismo que `native/Makefile`, con las mismas opciones, pero sin necesitar `make`:
//! es el camino para Windows, donde el crate `cc` localiza MSVC y prepara su entorno.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Context;

/// Nombre del ejecutable de los núcleos nativos.
pub const HELPER: &str = if cfg!(windows) {
    "gugolpi-native.exe"
} else {
    "gugolpi-native"
};

/// Paquete de T. Ooura, relativo a `native/`.
const OOURA: &str = "third_party/pi_fftc6";

/// Fuentes de GugolPi, relativas a `native/`.
const SOURCES: [&str; 3] = ["src/main.cpp", "src/superpi.cpp", "src/wprime.cpp"];

/// Ruta donde queda el ejecutable.
pub fn helper_path(root: &Path) -> PathBuf {
    root.join("native").join("build").join(HELPER)
}

/// Localiza el compilador de C o de C++ para la plataforma de este binario.
fn compiler(cpp: bool) -> anyhow::Result<cc::Tool> {
    let target = env!("XTASK_TARGET");
    cc::Build::new()
        .cpp(cpp)
        .target(target)
        .host(target)
        .opt_level(2)
        .debug(false)
        .cargo_metadata(false)
        .try_get_compiler()
        .with_context(|| {
            format!(
                "no se encuentra un compilador de {}",
                if cpp { "C++" } else { "C" }
            )
        })
}

/// Proceso del compilador con el entorno que necesita (MSVC lo trae en variables).
fn invoke(tool: &cc::Tool, native: &Path) -> Command {
    let mut command = Command::new(tool.path());
    command.current_dir(native);
    for (key, value) in tool.get_envs() {
        command.env(key, value);
    }
    command
}

/// Órdenes de compilación, en orden: los dos ficheros de Ooura y el enlace con el código de
/// GugolPi. Crea `native/build` si no existe.
pub fn commands(root: &Path) -> anyhow::Result<Vec<(String, Command)>> {
    let native = root.join("native");
    std::fs::create_dir_all(native.join("build")).context("no se pudo crear native/build")?;
    let c = compiler(false)?;
    let cxx = compiler(true)?;
    let msvc = cxx.is_like_msvc();
    let object = |name: &str| format!("build/{name}.{}", if msvc { "obj" } else { "o" });

    let mut steps = Vec::new();
    // pi_fftcs.c trae su propio main() interactivo: se renombra al compilar para enlazar sus
    // rutinas sin tocar el fichero. Los avisos del código de terceros se silencian.
    for (name, rename_main) in [("pi_fftcs", true), ("fftsg_hx", false)] {
        let mut command = invoke(&c, &native);
        let source = format!("{OOURA}/{name}.c");
        if msvc {
            command.args(["/nologo", "/O2", "/w"]);
            if rename_main {
                command.arg("/Dmain=pi_fftcs_original_main");
            }
            command.args([&format!("/I{OOURA}"), "/c", &source]);
            command.arg(format!("/Fo{}", object(name)));
        } else {
            command.args(["-O2", "-w"]);
            if rename_main {
                command.arg("-Dmain=pi_fftcs_original_main");
            }
            command.args([&format!("-I{OOURA}"), "-c", &source, "-o", &object(name)]);
        }
        steps.push((format!("native-{name}"), command));
    }

    let mut link = invoke(&cxx, &native);
    let objects = [object("pi_fftcs"), object("fftsg_hx")];
    if msvc {
        link.args([
            "/nologo",
            "/O2",
            "/std:c++17",
            "/utf-8",
            "/EHsc",
            "/W3",
            "/Iinclude",
        ]);
        link.args(SOURCES).args(&objects);
        link.args(["/Fobuild\\", &format!("/Febuild\\{HELPER}")]);
    } else {
        link.args([
            "-O2",
            "-std=c++17",
            "-Wall",
            "-Wextra",
            "-Wpedantic",
            "-Iinclude",
        ]);
        link.args(SOURCES).args(&objects);
        link.args(["-pthread", "-lm", "-o", &format!("build/{HELPER}")]);
    }
    steps.push(("native-link".to_owned(), link));
    Ok(steps)
}

/// Compila mostrando la salida del compilador; es el comando `cargo xtask build-native`.
pub fn build(root: &Path) -> anyhow::Result<()> {
    for (name, mut command) in commands(root)? {
        println!("{name}: {}", crate::runner::describe(&command));
        let status = command
            .status()
            .with_context(|| format!("no se pudo lanzar el compilador ({name})"))?;
        anyhow::ensure!(status.success(), "{name} falló: {status}");
    }
    println!("Listo: {}", helper_path(root).display());
    Ok(())
}
