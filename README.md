# GugolPi

Benchmark de CPU multiplataforma con tres módulos y verificación matemática del resultado:

| Módulo | Qué mide | Compatible con |
| --- | --- | --- |
| **Pi** | Dígitos de Pi por Gauss–Legendre con multiplicación FFT | SuperPi (1M, 32M…) |
| **Radical** | Raíces cuadradas de 1..N por Newton–Raphson | wPrime (32M, 1024M) |
| **Zeta** | Primos hasta N con criba de Eratóstenes segmentada | Propio de GugolPi (1G) |

Los tres módulos corren en modo single-core o multicore, se automatizan desde la CLI y producen un
fichero JSON sellado con un hash de integridad. Un cuarto modo, **Gúgol**, ejecuta cualquiera de
las tres cargas como stress test abierto (versión 1.2).

La especificación completa está en [SPEC.md](SPEC.md).

## Estado

Camino a la 1.0: los tres módulos, la CLI completa y la interfaz gráfica están implementados y
verificados. Falta la tabla de correlación con los originales y la publicación de releases
(versión 1.3 en la spec).

## Interfaz gráfica

`apps/gugolpi-gui` es una app de escritorio (Tauri 2) sobre el mismo núcleo: vistas Ejecutar
(módulo, tamaño, modo, hilos, repeticiones, barrido de escalado, progreso en vivo con los loops
de Pi), Suites, Clásico, Historial (los mismos JSON que escribe la CLI, con comprobación de
integridad) y Sistema. Los resultados se guardan en el directorio de datos de la aplicación.

La vista Clásico lanza Super PI Mod 1.5 XS y wPrime 1.55 originales, ocultos, y muestra su
tiempo, su traza y la verificación. Sólo funciona en Windows: el instalador de Windows lleva los
binarios como recurso. Esos resultados no se guardan en el historial.

Instaladores: cada push a `main` genera en la acción **GUI** de GitHub Actions un artefacto por
sistema: `gugolpi-gui-windows-latest` (instalador NSIS `.exe`, `.msi` y el ejecutable suelto),
`gugolpi-gui-macos-latest` (`.dmg`) y `gugolpi-gui-ubuntu-latest` (`.AppImage`, `.deb`).
Windows necesita WebView2, incluido en Windows 10/11.

Para compilarla en local (requiere Node 20+ y, en Windows, las herramientas de C++ de Visual
Studio):

```bash
cd apps/gugolpi-gui
npm ci
npm run tauri -- dev      # desarrollo con recarga en caliente
npm run tauri -- build    # instaladores en target/release/bundle/
```

`npm run dev` sin Tauri abre la interfaz en el navegador con un backend simulado, útil para
retocar el frontend.

## Uso rápido

```bash
cargo build --release
./target/release/gugolpi sysinfo
./target/release/gugolpi pi --size 1M                      # la cifra insignia, como SuperPi 1M
./target/release/gugolpi radical --size 32M --mode multi    # como wPrime 32M
./target/release/gugolpi zeta --size 10G --mode multi       # primos hasta 10^10
./target/release/gugolpi radical --size 32M --scaling       # barrido 1, 2, 4 … hilos
./target/release/gugolpi suite trio --repeat 3              # pi 1M + radical 32M + zeta 10G
./target/release/gugolpi compare results/trio-*/            # tabla comparativa
./target/release/gugolpi pi --size 1M --json > run.json
```

Opciones comunes: `--mode single|multi`, `--threads auto|physical|N`, `--affinity`, `--repeat N`,
`--scaling`, `--json`, `--quiet`, `--out DIR`.

Códigos de salida: `0` correcto, `1` error de uso, `2` verificación fallida (CPU inestable),
`3` recursos insuficientes.

Tiempos orientativos en un Apple M5 (10 núcleos): Pi 1M single 3,0 s, 32M 201 s · Radical 32M
multi 0,22 s · Zeta 10G single 3,8 s, multi 0,6 s. Pi 32M necesita unos 1,8 GB de RAM.

## Modo clásico y modo nativo experimental

Los tiempos de los módulos Pi y Radical no son los de Super PI ni wPrime. Para la cifra original
está el **modo clásico**: el repositorio incluye los binarios sin modificar
([third_party/classic](third_party/classic/README.md)) y `gugolpi classic` comprueba que están
intactos. En Windows los ejecuta **ocultos**, en un escritorio aparte que no se muestra, y
devuelve el tiempo que cronometra el propio programa
([ADR-0010](docs/adr/0010-lanzador-oculto-de-los-binarios-originales.md)):

```bash
gugolpi classic                              # lista los binarios y comprueba sus hashes
gugolpi classic superpi --size 1M            # Super PI Mod 1.5 XS, de 16K a 32M
gugolpi classic wprime --size 1024M          # wPrime 1.55, 32M o 1024M, con todos los hilos
gugolpi classic wprime --threads 4 --json    # hilos fijados y salida en JSON
```

Super PI se verifica cotejando los decimales que escribe con la referencia de GugolPi; wPrime,
con su propio mensaje de éxito y cero errores en todos los hilos. `--show` deja ver la ventana
y `--timeout` cambia el límite de espera (dos horas).

El **modo nativo experimental** son núcleos en C++ que buscan parecerse a los originales
([native](native/README.md)): Pi sobre las rutinas de Takuya Ooura y wPrime. Tampoco dan el
tiempo de los originales; son bastante más rápidos.

```bash
make -C native
./target/release/gugolpi native pi --size 1M
./target/release/gugolpi native wprime --size 32M
```

## Comparabilidad

Cada resultado lleva `score_version`. Sólo son comparables entre sí los runs con el mismo valor,
el mismo test, tamaño y modo, y `official = true` (tamaño oficial, sin opciones que alteren la
carga, verificación correcta). Los tiempos absolutos no coinciden con SuperPi ni wPrime (son
binarios cerrados con su propia FFT y precisión x87), pero el algoritmo, los tamaños y el esquema
de informe son los mismos, así que la ordenación entre CPUs se mantiene.

## Estructura

```
crates/gugolpi-core/   biblioteca: benchmarks, resultados, ficha del sistema, suites
crates/gugolpi-cli/    binario `gugolpi`
apps/gugolpi-gui/      app de escritorio (Tauri 2 + Vite/TypeScript)
docs/adr/              decisiones de arquitectura
suites/                presets de suites (TOML)
native/                núcleos nativos experimentales en C++17
third_party/classic/   binarios originales de Super PI y wPrime
xtask/                 auditoría y compilación de `native/` (`cargo xtask`)
```

## Desarrollo

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

La CI exige formato, clippy sin avisos, tests en Linux, macOS y Windows, y `cargo deny`.
Las convenciones están en [CONTRIBUTING.md](CONTRIBUTING.md).

## Auditoría

Un solo comando lo comprueba, compila y ejecuta todo en una máquina y deja un paquete con los
resultados para depurar en otra. Sólo hace falta Rust ([rustup.rs](https://rustup.rs)) y el
compilador de C/C++ del sistema.

```bash
git clone https://github.com/ruvelro/GugolPi.git
cd GugolPi
./audit.sh            # macOS y Linux
audit.cmd             # Windows
```

Pasos: versiones de las herramientas, `cargo fmt --check`, clippy, tests, compilación de la CLI
y de los núcleos nativos, comprobación de los binarios originales y todos los benchmarks
(módulos Pi, Radical y Zeta y núcleos nativos) con `--debug`. Ningún fallo detiene la
auditoría. El resultado queda en `audit-results/gugolpi-audit-<so>-<arch>-<fecha>.tar.gz` con
`summary.md`, `summary.json`, la traza `audit.log` y la salida de cada paso en `logs/`.

| Opción | Efecto |
| --- | --- |
| `--quick` | Sólo los tamaños pequeños: un par de minutos en vez de la batería hasta 32M y 1024M |
| `--probe-classic` | En Windows, abre Super PI y wPrime originales, vuelca el árbol de su ventana y los cierra |
| `--gui` | Incluye la GUI de Tauri en clippy y tests |
| `--verbose` | Repite en pantalla la traza de `audit.log` |
| `--out DIR` | Directorio de resultados |

Es `cargo xtask audit`; `cargo xtask build-native` compila `native/` sin `make`. La acción
«Auditoría» de GitHub ejecuta la versión rápida en Linux, macOS y Windows y guarda el paquete
como artefacto.

Cualquier comando de la CLI admite `--debug` (o `GUGOLPI_DEBUG=1`): escribe por stderr los
argumentos, las rutas que busca, los procesos que lanza y los hashes que coteja.

## Licencia

MIT. Ver [LICENSE](LICENSE).
