# Changelog

Formato: [Keep a Changelog](https://keepachangelog.com/es/1.1.0/). Versionado semántico.

## [Unreleased]

### Seguridad

- Dependencias actualizadas (`cargo update`): `url` 2.5.9 (RUSTSEC-2026-0592) y `cookie` 0.18.3
  (RUSTSEC-2026-0594), ambas arrastradas por Tauri (2.11 → 2.13), y sustituidas las versiones
  retiradas de `yoke-derive` y `async-executor`. `deny.toml` ya no ignora los avisos de crates
  sin mantenimiento, que han salido del árbol.

### Añadido

- Modo clásico ejecutable: `gugolpi classic superpi --size <16K…32M>` y `gugolpi classic wprime
  --size <32M|1024M> [--threads N]` lanzan en Windows los binarios originales en un escritorio
  oculto, los manejan con mensajes de ventana y devuelven el tiempo que cronometran ellos, con
  las iteraciones y el checksum de Super PI. Verificación: decimales de `pi_data.txt` contra la
  referencia, o éxito y cero errores en wPrime. Opciones `--show`, `--timeout`, `--json`. Crate
  nuevo `gugolpi-classic` (ADR-0010); la auditoría los ejecuta en Windows.
- Vista «Clásico» en la GUI: lanza los originales ocultos, con traza en vivo, cancelación y
  tarjeta de resultado. El instalador de Windows incluye los binarios como recurso.
- `gugolpi_classic::Request` lleva un `CancelToken` para cancelar un run clásico.
- `gugolpi_core::pi_prefix`: referencia SHA-256 de los decimales de pi sin los 16 últimos,
  compartida por el modo nativo y el clásico.
- Auditoría automatizada: `./audit.sh` / `audit.cmd` (`cargo xtask audit`) comprueba formato,
  clippy y tests, compila la CLI y los núcleos nativos, ejecuta todos los benchmarks con trazas
  y deja `audit-results/gugolpi-audit-<so>-<arch>-<fecha>.tar.gz`. Opciones `--quick`,
  `--probe-classic` (Windows: vuelca las ventanas de los binarios originales), `--gui`,
  `--verbose` y `--out`. Acción «Auditoría» en GitHub con el paquete como artefacto.
- `cargo xtask build-native`: compila `native/` sin `make`, también con MSVC.
- `--debug` (o `GUGOLPI_DEBUG=1`) en la CLI y `--debug` en `gugolpi-native`: trazas por stderr.

- Workspace con `gugolpi-core` y `gugolpi-cli`, CI en Linux, macOS y Windows, `cargo deny`.
- API del núcleo: `Benchmark`, `RunConfig`, `RunResult` (esquema 1, sellado SHA-256),
  `Progress`, `CancelToken`, `SystemInfo`.
- Módulo Pi (compatible con SuperPi): aritmética propia en base 10^4 con FFT en `f64` y dígitos
  balanceados, Gauss–Legendre con 19 loops en 1M y 24 en 32M, referencias SHA-256 de 16K a 32M
  generadas con una implementación independiente, modo multi por instancias.
- Módulo Radical (compatible con wPrime): Newton–Raphson en `f64`, tamaños 32M y 1024M,
  single/multi, reparto dinámico o estático, afinidad, checksum determinista.
- Módulo Zeta (primos): criba de Eratóstenes segmentada con rueda 30, tamaños 1G, 10G y 100G,
  verificación de π(N) y suma de primos contra referencias independientes.
- CLI: `pi`, `radical`, `zeta` (con `--scaling`), `suite` (presets `classic`, `trio`, `full` o
  TOML propio, `summary.csv`), `compare`, `sysinfo`; `--json`, `--out`, `--repeat`, `--quiet`.
- GUI de escritorio (Tauri 2): ejecutar módulos y suites con progreso en vivo, historial con
  comprobación de integridad y ficha del sistema; instaladores para Windows, macOS y Linux
  generados en CI.
- Módulo `suite` en el núcleo (presets y expansión a jobs) compartido por CLI y GUI.
- Radical coteja el checksum determinista de todas las raíces con una referencia embebida en
  32M, 128M, 1024M y 4096M (`verification.reason = checksum_mismatch` si difiere).
- `verification.reason`: motivo legible por máquina (`digest_mismatch`, `fft_rounding`,
  `tolerance_errors`, `incomplete_range`, `count_mismatch`, `checksum_mismatch`,
  `no_reference`) junto al texto `detail`.
- `test.affinity_applied` y `test.priority_applied`: lo que el sistema concedió frente a lo
  pedido (`affinity`, `high_priority`). La CLI y la GUI avisan cuando difieren.
- `--high-priority` (eleva la prioridad de los hilos de cálculo, nunca por defecto) y
  `--warmup` (un run previo sin medir) en `pi`, `radical`, `zeta` y `suite`.
- `system.l1d_cache_bytes` y `system.hypervisor` (x86-64 vía CPUID).
- `RunResult::parse_json` comprueba `schema_version` y da un error claro ante ficheros de
  versiones futuras; `compare` y el historial de la GUI lo usan.
- `compare` agrupa los runs multi también por número de hilos y avisa si mezcla rutas de cálculo
  distintas.
- Tests: caminos de verificación fallida y de memoria insuficiente, propiedades de la
  multiplicación contra `num-bigint`, historial de la GUI, Pi 1M dorado (`#[ignore]`).
- Benchmarks de regresión con criterion (`cargo bench -p gugolpi-core`).
- CI: job con el MSRV declarado, `tsc` del frontend, acción nocturna (tests lentos y avisos de
  seguridad) y workflow de release por etiqueta `v*`.
- ADR-0007 (una sola ruta de cálculo escalar) y ADR-0008 (qué entra en el tiempo y qué se
  informa).

- Modo clásico (ADR-0009): los binarios originales Super PI Mod 1.5 XS y wPrime 1.55 van en
  `third_party/classic/`; `gugolpi classic` los lista y comprueba sus SHA-256. Aún no los lanza.
- Modo nativo experimental (ADR-0009): núcleos en C++17 en `native/` y comandos
  `gugolpi native pi` (AGM y FFT sobre las rutinas de `pi_fftcs` de T. Ooura, 16K–32M, dígitos
  cotejados con referencia) y `gugolpi native wprime` (Newton multihilo). No puntúan.

### Cambiado

- `tool.simd_level` indica la ruta de cálculo usada (`scalar`); la capacidad SIMD de la CPU
  pasa a ser sólo informativa en `system.simd_level`.
- La oficialidad de un tamaño se decide por su valor: `32000000` es `32M` y puntúa.
- El tiempo de Pi excluye la conversión de los dígitos a texto y su hash; `per_thread_seconds`
  es el tiempo de cálculo de cada instancia.
- `--save-digits` ya no se serializa en el resultado ni entra en el hash de integridad.
- El commit embebido lleva el sufijo `-dirty` si la build tenía cambios sin commitear.
- Las unidades de progreso son identificadores (`digits`, `numbers`) que cada interfaz traduce.
- Estimación de memoria de Zeta proporcional a los hilos.
- La GUI recoge la ficha del sistema al empezar cada sesión, no al arrancar la aplicación.

### Corregido

- La GUI podía quedar bloqueada en "ya hay una ejecución en curso" si el hilo de la sesión no
  arrancaba.
- `affinity` se anotaba como aplicada aunque el sistema la ignorase (macOS).

### Puntuación

- `score_version` = 2: la tabla de twiddles de la FFT pasa de `n` a `n/2` entradas (268 MB
  menos en Pi 32M) y la multiplicación reutiliza sus búferes de dígitos balanceados. La
  aritmética es la misma; cambia el patrón de memoria y por tanto los tiempos.
- `score_version` = 1: primera implementación, nunca publicada.
