# ADR-0008: Qué entra en el tiempo medido y qué se informa de lo pedido al sistema

- Estado: aceptada
- Fecha: 2026-10-01

## Contexto

La spec exige medir sólo el cálculo (nunca la E/S ni la conversión de dígitos) e informar de lo
que de verdad ocurrió. La primera implementación incluía en el tiempo de Pi la conversión de los
dígitos a texto y su SHA-256 (11 ms en 1M), anotaba `affinity: true` aunque el sistema ignorase
la petición (macOS no fija hilos a núcleos), y escribía en el resultado la ruta local de
`--save-digits`.

## Decisión

- Pi devuelve los dígitos en punto fijo; la conversión a texto, el hash y el fichero ocurren con
  el cronómetro parado. El tiempo por instancia es el de cálculo (`compute_seconds`) y el total
  es el de pared desde el arranque de la primera instancia hasta el final de la última.
- El resultado distingue lo pedido de lo concedido: `affinity` y `high_priority` en la
  configuración, `affinity_applied` y `priority_applied` en `test`. La CLI y la GUI muestran
  "no concedida por el sistema" cuando difieren.
- Las opciones que no describen la carga ni el run (`save_digits`) no se serializan ni entran en
  el hash de integridad.
- La verificación lleva un motivo legible por máquina (`verification.reason`) además del texto
  en español (`detail`); las unidades de progreso son identificadores (`digits`, `numbers`) que
  cada interfaz traduce.
- Radical compara además el checksum determinista de todas las raíces con una referencia
  embebida para los tamaños listados: detecta errores silenciosos que la tolerancia `x² = k`
  dejaría pasar.
- `--high-priority` (nunca por defecto) y `--warmup` reducen el ruido de medición sin alterar
  la carga, así que no afectan a `official`.

## Consecuencias

- Los ficheros de resultado describen hechos, no intenciones, y no contienen rutas locales.
- El esquema sigue en la versión 1: los campos nuevos tienen valor por defecto y los ficheros
  antiguos se leen igual.
