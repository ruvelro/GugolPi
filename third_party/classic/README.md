# Binarios originales (modo clásico)

Programas de terceros, sin modificar, que el modo clásico de GugolPi ejecuta para dar la cifra
original en vez de una aproximación (ADR-0009). No forman parte del código de GugolPi ni están
cubiertos por su licencia MIT: cada uno conserva la de su autor.

| Programa | Fichero | SHA-256 | Origen |
| --- | --- | --- | --- |
| Super PI Mod 1.5 XS | `superpi-mod-1.5-xs/super_pi_mod.exe` | `c6bfdcb2de4612103a132c956006dc993232e291eb180e846695fc8937b69932` | [TechPowerUp](https://www.techpowerup.com/download/super-pi/), `super_pi_mod-1.5.zip` |
| wPrime 1.55 | `wprime-1.55/wPrime.exe` | `3bbae2382bed7399081cb9de018a6e59762c0711d25eab498d96ddf2d2defb44` | [wprime.net](https://www.wprime.net), `wprime_155.zip` (copia de Internet Archive de 2008) |

`gugolpi classic` comprueba estos hashes; los tiene embebidos en
`crates/gugolpi-core/data/classic_manifest.json`.

## Procedencia y licencias

- **Super PI**: el zip descargado tiene el SHA-256 que publica TechPowerUp
  (`b8cb0d0d…bbac47`). `super_pi.txt`, incluido tal cual, dice que el programa es gratuito y de
  libre circulación. El mod 1.5 (milisegundos y checksum) es de XtremeSystems y es la versión
  que acepta HWBOT.
- **wPrime**: la web del autor declara que es freeware y que se puede descargar, distribuir y
  alojar sin pedir permiso, con el ruego de enlazar a [wprime.net](https://www.wprime.net). La
  web no respondía al preparar esto, así que el zip (`91d0770f…f7d0f1`) viene de la copia que
  Internet Archive guardó del fichero oficial el 18-07-2008; no hay un hash publicado por el
  autor con el que cotejarlo. La 1.55 es la versión que acepta HWBOT.

## Qué son

Los dos son ejecutables de ventana de 32 bits para Windows, sin línea de órdenes. wPrime 1.55
está hecho en Visual Basic 6, lleva CPU-Z dentro y pide permisos de administrador.

GugolPi no los ejecuta desde aquí: comprueba el hash, copia el binario a un directorio temporal
y lo lanza en un escritorio oculto (`gugolpi classic superpi`, `gugolpi classic wprime`;
ADR-0010). A wPrime lo lanza sin elevación (`RunAsInvoker`).
