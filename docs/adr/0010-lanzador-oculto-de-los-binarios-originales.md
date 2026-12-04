# ADR-0010: Lanzador oculto de los binarios originales

- Estado: aceptada
- Fecha: 2026-12-03

## Contexto

El modo clásico (ADR-0009) tiene que ejecutar Super PI Mod 1.5 XS y wPrime 1.55 y devolver la
cifra que dan ellos, a ser posible sin que se vean sus ventanas. Ninguno tiene línea de
órdenes ni escribe el tiempo en un fichero:

- Super PI es un ejecutable de 32 bits empaquetado. El test se elige en un diálogo y el tiempo
  se pinta en la ventana; no está en ningún control.
- wPrime es Visual Basic 6. Sus botones sólo lanzan de 1M a 256M, pero lleva una consola de
  texto (un formulario que no se muestra) que acepta `ft <hilos>` y `st <test>` y registra el
  resultado. Pide elevación por su manifiesto.

Parchear los binarios o inyectarles código queda descartado: dejarían de ser los originales.

## Decisión

Un crate aparte, `gugolpi-classic`, que sólo hace algo en Windows:

- **Copia comprobada.** Se lee el binario, se coteja su SHA-256 con el catálogo del núcleo y
  se ejecuta una copia de esos mismos bytes en un directorio temporal, que se borra al acabar.
  Así los ficheros que escribe el programa no ensucian `third_party/classic/`.
- **Escritorio aparte.** El proceso se crea en un escritorio de Windows propio
  (`CreateDesktopW`, `STARTUPINFOW.lpDesktop`) que nunca se muestra. Las ventanas existen y
  responden a mensajes, pero no aparecen en pantalla ni roban el foco. `--show` lo ejecuta en
  el escritorio del usuario.
- **Mensajes, no ratón ni teclado simulados.** Se maneja con los mensajes que generaría un
  usuario (`WM_COMMAND`, `CB_SETCURSEL`, `WM_SETTEXT`, Intro), dirigidos a ventanas del proceso
  lanzado. No se usa `SendInput` ni se toca ninguna otra ventana.
- **Super PI.** Orden de menú 503, lista 108 del diálogo «Setting», aceptar los avisos «Start»
  y «Finish». El resultado se lee de la memoria del proceso (`ReadProcessMemory` sobre la
  imagen del ejecutable), donde guarda las mismas líneas que pinta: el tiempo de cada
  iteración, el total y el checksum. Los decimales de `pi_data.txt` se cotejan con la
  referencia de `gugolpi_core::pi_prefix`, salvo los 16 últimos.
- **wPrime.** Se escribe en su consola `ft <hilos>` y `st <test>` y se lee el registro: tiempo
  («Process completed in … seconds.»), errores por hilo y «Test completed successfully.». Se
  lanza con `__COMPAT_LAYER=RunAsInvoker` para que no pida elevación.
- **Limpieza.** El proceso va en un *job object* que lo termina si GugolPi muere, y hay un
  límite de tiempo (`--timeout`, dos horas por defecto).
- **`unsafe`.** Las llamadas a Win32 necesitan `unsafe`. Se concentran en el módulo privado
  `gugolpi_classic::win`, tras funciones seguras; es la única excepción a la regla del
  workspace junto al futuro módulo `simd`. El núcleo sigue sin `unsafe`.

El resultado es un `ClassicRun`, no un `RunResult`: no lleva `score_version` ni entra en
`compare`, porque la cifra es del programa original y no de GugolPi.

## Consecuencias

- El tiempo es el que cronometra el original; GugolPi sólo lo transcribe. El tiempo del
  lanzador (arranque, diálogos) se informa aparte y no cuenta.
- Sólo Windows sobre x86 (o su emulación). En otros sistemas `gugolpi classic <programa>`
  termina con un error claro y la auditoría omite esos benchmarks.
- Depende de detalles internos de dos versiones concretas (identificadores de controles,
  formato de las líneas). Están fijadas por SHA-256, así que no pueden cambiar sin que el
  catálogo lo detecte; los tests de Windows ejecutan los dos programas de verdad en cada CI.
- Super PI sólo conserva en memoria las últimas líneas: en los tests grandes las primeras
  iteraciones no se pueden recuperar. El total y el checksum siempre están.
- `RunAsInvoker` evita el aviso de UAC, pero sólo se ha probado en cuentas con privilegios de
  administrador (los runners de GitHub). Si en una cuenta sin ellos wPrime no arranca, el
  lanzador lo dirá con un error o agotará la espera de arranque.
- Leer la memoria de otro proceso y crear escritorios puede llamar la atención de un
  antivirus. El proceso leído es siempre el hijo que se acaba de lanzar.
- La CLI y la GUI usan la misma API (`Request`, `run`). La petición lleva un `CancelToken`:
  al cancelarla se termina el programa. En la GUI comparte la reserva de ejecución con los
  módulos de GugolPi, así que nunca coinciden dos benchmarks.
- Los binarios viajan en el instalador de Windows como recurso de la aplicación
  (`tauri.windows.conf.json`); los de macOS y Linux no los llevan.
