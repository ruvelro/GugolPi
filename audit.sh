#!/bin/sh
# Auditoría completa de GugolPi en macOS y Linux. Comprueba, compila y ejecuta todo y deja un
# .tar.gz con los resultados en audit-results/. Opciones: ./audit.sh --help
set -u
cd "$(dirname "$0")" || exit 1

# rustup instala cargo en ~/.cargo/bin, que no siempre está en el PATH de un shell nuevo.
PATH="$PATH:$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin"
export PATH

if ! command -v cargo >/dev/null 2>&1; then
    echo "No se encuentra cargo. Instala Rust desde https://rustup.rs y vuelve a lanzar ./audit.sh" >&2
    exit 1
fi

exec cargo run --quiet --package xtask -- audit "$@"
