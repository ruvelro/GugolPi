# Núcleos nativos experimentales

Núcleos de benchmark en C++17, sin dependencias externas, que buscan parecerse a los originales
(ADR-0009). Son experimentales: no puntúan ni se comparan con los módulos Pi, Radical y Zeta.

| Núcleo | Qué hace | Código |
| --- | --- | --- |
| Super PI | Dígitos de π por AGM (Gauss-Legendre) y FFT real en `double`, un hilo | `include/gugolpi_native/superpi.hpp`, `src/superpi.cpp` |
| wPrime | Raíces cuadradas de 1..N por Newton-Raphson, multihilo | `include/gugolpi_native/wprime.hpp`, `src/wprime.cpp` |

## Compilar

```bash
make -C native
```

Deja `native/build/gugolpi-native`. Hace falta un compilador de C y otro de C++17; nada más.

Sin `make` (Windows con MSVC, por ejemplo), lo mismo con las mismas opciones:

```bash
cargo xtask build-native
```

## Ejecutar

```bash
native/build/gugolpi-native pi --size 1M
native/build/gugolpi-native pi --size 32M
native/build/gugolpi-native wprime --size 32M
native/build/gugolpi-native wprime --size 1024M --threads 8
```

Lo mismo desde la CLI de GugolPi, que además coteja los dígitos de Pi con su referencia:

```bash
gugolpi native pi --size 1M
gugolpi native pi --size 32M
gugolpi native wprime --size 32M
gugolpi native wprime --size 1024M
```

Pi admite los tamaños de Super PI (`16K` … `32M`) o un número de dígitos; wPrime, `32M`,
`1024M` o un N libre. Sin `--threads`, wPrime usa todas las CPU lógicas. `--json` da una línea
JSON; el código de salida es 2 si la verificación falla. `--debug` añade por stderr el
compilador, los parámetros elegidos y el detalle del resultado.

## Usarlo desde otro programa

```cpp
#include "gugolpi_native/superpi.hpp"
#include "gugolpi_native/wprime.hpp"

gugolpi::native::PiConfig pi_config;
pi_config.digits = 1 << 20;                       // 1M
const auto pi = gugolpi::native::run_pi(pi_config);
// pi.seconds, pi.loops, pi.decimals

gugolpi::native::WPrimeConfig wprime_config;
wprime_config.count = 32'000'000;
wprime_config.threads = 0;                        // todas las CPU lógicas
const auto wprime = gugolpi::native::run_wprime(wprime_config);
// wprime.seconds, wprime.errors, wprime.verified()
```

En los dos sólo se mide el cálculo: reservar memoria, elegir la base de la FFT y convertir los
dígitos a texto quedan fuera.

## Super PI: de dónde sale y cuánto se parece

La aritmética de precisión múltiple y la FFT son las de Takuya Ooura: `pi_fftcs.c` (la variante
que ahorra memoria) y `fftsg_hx.c`, del paquete `pi_fftc6` de
<https://www.kurims.kyoto-u.ac.jp/~ooura/pi_fft.html>. El paquete está en
`third_party/pi_fftc6/` **sin modificar** (el `.tgz` descargado tiene el SHA-256
`1b71a8dd76c964071352ddf4604aba0a348dfd4a5e4d7455bf0670a7ce097cb9`): su licencia permite usar
y modificar el código y distribuir el paquete original. `pi_fftcs.c` trae un `main()`
interactivo que se renombra al compilar (`-Dmain=…`) para enlazar sus rutinas sin tocar el
fichero. `superpi.cpp` es código de GugolPi: reserva la memoria, sigue la secuencia AGM
descrita en el README de Ooura y mide cada iteración.

Lo que coincide con Super PI: AGM con FFT en `double`, un hilo, base 10^4 (un «1M» son
exactamente 1 048 576 dígitos con una FFT de 2^18 puntos) y una memoria del mismo orden
(9 MB en 1M, 288 MB en 32M).

Lo que no coincide:

- **El tiempo.** En un Apple M5 tarda 0,69 s en 1M y entre 32 y 37 s en 32M. Super PI tarda
  varios segundos en 1M y minutos en 32M en las CPU x86 más rápidas: es código x87 de 1995 y
  este es código actual compilado con optimización.
- **Los loops.** La variante de Ooura converge en 16 iteraciones para 1M y 21 para 32M;
  Super PI muestra 19 y 24.
- **Los últimos decimales.** El cálculo no lleva cifras de guarda y los 4 o 5 últimos
  decimales salen mal; la verificación coteja todos menos los 16 últimos
  (`kPiUncheckedTailDigits`).

## wPrime: cuánto se parece

Sigue la descripción del autor (arranque en k/2, Newton hasta el cambio de signo, iteraciones
fijas de afinado, comprobación x² = k), pero el original es un programa en Visual Basic 6 sin
código publicado y el número de iteraciones de afinado es una suposición. En un Apple M5 de 10
núcleos tarda unos 0,15 s en 32M y entre 5 y 8 s en 1024M, mucho menos de lo que tardaría el
original en una máquina equivalente.
