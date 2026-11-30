# ADR-0009: Modo clásico con los binarios originales y modo nativo experimental

- Estado: aceptada
- Fecha: 2026-11-30

## Contexto

El requisito del proyecto es que un Super PI 32M o un wPrime 1024M pasados con GugolPi den el
mismo resultado que con la herramienta original. Los módulos Pi y Radical no lo cumplen ni
pueden cumplirlo: los originales son binarios cerrados (Super PI es código x87 de 1995; wPrime
1.55 es Visual Basic 6) y el tiempo es una propiedad de ese binario, no del algoritmo. En un
Apple M5 de 10 núcleos Radical 1024M tarda 7,9 s, menos que el récord mundial de wPrime 1024M
(8,3 s en 96 núcleos): la carga no es la misma.

## Decisión

- **Modo clásico.** GugolPi incluye los binarios originales sin modificar en
  `third_party/classic/` (Super PI Mod 1.5 XS y wPrime 1.55, las versiones que acepta HWBOT) y
  los ejecuta para dar su cifra. El núcleo guarda su catálogo con procedencia, licencia y
  SHA-256 (`classic`), y `gugolpi classic` comprueba que siguen intactos. Sólo se pueden
  ejecutar en Windows sobre x86.
- **Modo nativo experimental.** Núcleos en C++17 en `native/`, sin dependencias, que buscan
  parecerse a los originales. Se compilan aparte en un ejecutable, `gugolpi-native`, y la CLI lo
  lanza como proceso (`gugolpi native`): el núcleo en Rust no cambia y sigue sin `unsafe`. Sus
  resultados no son un `RunResult`, no llevan `score_version` y no entran en `compare`.
- Los módulos Pi, Radical y Zeta quedan como están, con su propia puntuación.

## Consecuencias

- La única cifra que se presenta como «la de Super PI» o «la de wPrime» es la del modo clásico.
- El repositorio lleva 1,7 MB de binarios de terceros con sus propias licencias, fuera de la MIT
  del proyecto; un test comprueba sus hashes.
- Queda abierto el lanzador oculto de los originales: son programas de ventana sin línea de
  órdenes y hay que automatizarlos y probarlos en Windows.
- El núcleo nativo de Pi usa las rutinas de `pi_fftcs` de Takuya Ooura. Su licencia permite
  usar y modificar el código y distribuir el paquete original, no versiones modificadas: el
  paquete va intacto en `native/third_party/pi_fftc6/` y el código que lo llama se escribe
  aparte. Sus dígitos se cotejan con una referencia propia, sin los 16 últimos decimales.
- Ningún núcleo nativo reproduce el tiempo del original. El de Pi tarda 0,69 s en 1M y unos
  35 s en 32M en un Apple M5, varias veces menos que Super PI en las CPU x86 más rápidas, y
  converge en 16 y 21 loops en vez de 19 y 24.
- El modo nativo de wPrime no reproduce el tiempo del original: sigue la descripción pública del
  algoritmo, pero el original gasta mucho más por raíz y no hay código con el que cotejarlo.
