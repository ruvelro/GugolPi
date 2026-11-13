# Contribuir a GugolPi

## Principios

- La API del núcleo (`Benchmark`, `RunConfig`, `RunResult`, `Progress`) es estable: los campos
  nuevos son opcionales y compatibles con ficheros antiguos.
- El núcleo no hace `panic` ni usa `unwrap`/`expect`; los errores son `gugolpi_core::Error`.
- El núcleo no sabe de terminales ni de JSON bonito: la presentación vive en la CLI o la GUI.
- Todo lo que mueve los tiempos vive en `gugolpi_core::score` y exige subir `SCORE_VERSION`
  con una entrada en el changelog.
- Sin `unsafe` en el workspace. Los runs oficiales usan una única ruta escalar (ADR-0007); una
  ruta SIMD futura iría en un módulo aparte, aislada tras funciones seguras y probada contra la
  versión escalar.
- El tiempo medido es sólo cálculo y el resultado distingue lo pedido de lo concedido
  (ADR-0008).

## Flujo

1. Rama desde `main`.
2. `cargo fmt --all`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
   `cargo test --workspace`.
3. Commits en formato [Conventional Commits](https://www.conventionalcommits.org/) en español o
   inglés: `feat(radical): reparto estático`, `fix(cli): código de salida en --help`.
4. Cambios de comportamiento visibles: entrada en `CHANGELOG.md`.
5. Decisiones de diseño: un ADR nuevo en `docs/adr/` (plantilla en `0000-plantilla.md`).
6. Pull request; la CI debe estar en verde.

## Tests

- Unitarios junto al código (`#[cfg(test)]`), incluidos los caminos de verificación fallida y
  de memoria insuficiente, y propiedades de `bignum` contra `num-bigint` (proptest).
- Integración de la CLI en `crates/gugolpi-cli/tests/`; el crate de la GUI prueba el historial.
- Tests dorados: Pi 16K en la suite normal, 256K en el smoke test de CI y Pi 1M marcado
  `#[ignore]` (lo ejecuta la acción **Nocturna** con `cargo test --release -- --ignored`).
- Benchmarks de regresión con criterion: `cargo bench -p gugolpi-core`. Un cambio > 5 % exige
  entrada en el changelog y, si toca la carga, subir `SCORE_VERSION` y regenerar
  `data/radical_reference.json` con `gugolpi radical --size <N> --json`.
- La CI comprueba además que el workspace compila con el `rust-version` declarado y que el
  frontend pasa `tsc`.
