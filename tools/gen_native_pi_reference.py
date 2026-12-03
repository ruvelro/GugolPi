#!/usr/bin/env python3
"""Genera la referencia de dígitos del núcleo nativo de Pi (modo nativo experimental).

El núcleo nativo trabaja sin cifras de guarda y sus últimos decimales no son fiables, así que
no puede cotejarse con el SHA-256 de los D decimales de `pi_reference.json`. Esta tabla guarda,
para cada tamaño, el SHA-256 de los D − TAIL primeros decimales.

Parte de un fichero de dígitos ya verificado, el que escribe el módulo Pi de GugolPi:

    gugolpi pi --size 32M --save-digits pi32m.txt     # debe terminar «verificado»
    python3 tools/gen_native_pi_reference.py pi32m.txt
"""
import hashlib
import json
import sys

TAIL = 16  # debe coincidir con kPiUncheckedTailDigits (native/include/gugolpi_native/superpi.hpp)
# y con gugolpi_core::pi_prefix::UNCHECKED_TAIL
LABELS = ["16K", "32K", "64K", "128K", "256K", "512K", "1M", "2M", "4M", "8M", "16M", "32M"]


def main() -> None:
    digits_path = sys.argv[1]
    out_path = sys.argv[2] if len(sys.argv) > 2 else "crates/gugolpi-core/data/pi_prefix_reference.json"
    text = open(digits_path, encoding="ascii").read().strip()
    assert text.startswith("3."), "el fichero debe empezar por 3."
    decimals = text[2:]
    sizes = []
    for index, label in enumerate(LABELS):
        digits = 1 << (14 + index)
        if digits > len(decimals):
            break
        checked = digits - TAIL
        sizes.append(
            {
                "label": label,
                "digits": digits,
                "checked_digits": checked,
                "sha256": hashlib.sha256(decimals[:checked].encode("ascii")).hexdigest(),
            }
        )
    table = {
        "method": "SHA-256 de los (digits - unchecked_tail) primeros decimales de Pi, tomados de un run verificado del módulo Pi de GugolPi. Regenerar con tools/gen_native_pi_reference.py.",
        "unchecked_tail": TAIL,
        "sizes": sizes,
    }
    with open(out_path, "w", encoding="utf-8") as out:
        json.dump(table, out, indent=2, ensure_ascii=False)
        out.write("\n")
    print(f"{len(sizes)} tamaños escritos en {out_path}")


if __name__ == "__main__":
    main()
