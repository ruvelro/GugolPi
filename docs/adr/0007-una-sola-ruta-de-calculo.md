# ADR-0007: Una sola ruta de cálculo escalar en los runs oficiales

- Estado: aceptada (sustituye el despacho SIMD en tiempo de ejecución de la spec §8)
- Fecha: 2026-10-01

## Contexto

La spec preveía un único binario con despacho SIMD en tiempo de ejecución (AVX2, AVX-512, NEON)
y guardar el nivel usado en el resultado. Eso rompe la comparabilidad por diseño: una CPU con
AVX-512 y otra con AVX2 harían trabajo distinto con el mismo `score_version`, y cada ruta nueva
movería los tiempos de una parte del parque. Mientras tanto, el campo `simd_level` informaba de
la capacidad de la CPU aunque el código no la usara, lo que inducía a pensar que sí.

SuperPi evitó este problema con un único camino x87: su cifra fue comparable veinte años porque
todas las CPUs ejecutaban las mismas instrucciones.

## Decisión

- Los runs oficiales usan una única ruta de cálculo escalar y portable, compilada para la
  arquitectura base de cada plataforma (`x86-64` sin `target-cpu`, `aarch64`). Se identifica
  como `score::CODE_PATH = "scalar"` y se guarda en `tool.simd_level`.
- La capacidad SIMD de la CPU se sigue recogiendo, pero como dato de la máquina
  (`system.simd_level`), no como descripción del código ejecutado.
- Si en el futuro se añade una ruta SIMD, será opcional (`--engine simd`), producirá
  `official = false` o un `score_version` propio, y `compare` separará los grupos por ruta de
  cálculo. `compare` ya avisa cuando mezcla rutas distintas.
- El kernel escalar se optimiza antes de congelar la puntuación, no después: la tabla de
  twiddles a `n/2` puntos y los búferes reutilizados de la multiplicación entran en
  `score_version` 2.

## Consecuencias

- Dos máquinas con el mismo `score_version` hacen exactamente el mismo trabajo; la única
  variable es la CPU.
- El rendimiento absoluto es menor que el de una ruta vectorizada a mano. Es el precio de la
  comparabilidad y coincide con la filosofía del original.
- El módulo `simd` previsto en la spec queda fuera de la 1.0; el lint `unsafe_code = "deny"`
  sigue en todo el workspace.
