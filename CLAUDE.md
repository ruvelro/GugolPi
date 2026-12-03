# GugolPi

Benchmark de CPU en Rust. La spec completa está en `SPEC.md`; léela antes de tocar el núcleo.

## Reglas

- Sin `unwrap`/`expect`/`panic` en `gugolpi-core` (clippy lo deniega). Errores por `Error`.
- Sin `unsafe` fuera del módulo `simd` (aún no existe) y de `gugolpi_classic::win` (Win32,
  ADR-0010).
- El núcleo no imprime ni serializa a formatos de presentación; eso es de la CLI/GUI.
- `third_party/classic/` son binarios originales de terceros: no se modifican (un test coteja
  sus hashes). `gugolpi-classic` los lanza ocultos en Windows; al tocarlo, comprobar también
  `cargo clippy -p gugolpi-cli -p gugolpi-classic --all-targets --target x86_64-pc-windows-msvc`.
  `native/` es C++17 experimental, se compila con `make -C native` (ADR-0009).
- `./audit.sh` (`cargo xtask audit`) lo comprueba y ejecuta todo y deja el paquete en
  `audit-results/`. Un benchmark o comando nuevo se añade también a `xtask/src/audit.rs`.
- Cambios que muevan tiempos: `score::SCORE_VERSION` + `CHANGELOG.md`.
- Decisiones de diseño: ADR en `docs/adr/`. Commits: Conventional Commits.
- Antes de dar algo por hecho: `cargo fmt --all`, `cargo clippy --workspace --all-targets
  --all-features -- -D warnings`, `cargo test --workspace`.

## Toolchain en esta máquina

`cargo` está en `/opt/homebrew/opt/rustup/bin` (añadir al PATH en cada shell).
