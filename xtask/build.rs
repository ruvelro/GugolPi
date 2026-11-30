//! Pasa a `xtask` el triple para el que se compila: lo necesita para localizar el compilador
//! de C/C++ del sistema (crate `cc`) fuera de un `build.rs`.

fn main() {
    let target = std::env::var("TARGET").unwrap_or_default();
    println!("cargo:rustc-env=XTASK_TARGET={target}");
}
