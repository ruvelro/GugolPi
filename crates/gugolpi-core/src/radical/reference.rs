//! Tabla de referencia embebida: checksum de las raíces de 1..N por tamaño.
//!
//! El checksum es la suma módulo 2^64 de los bits IEEE 754 de cada raíz tal como la calcula
//! [`super::newton_sqrt`]. No es una verificación matemática independiente (esa es `x² = k`,
//! valor a valor): es una referencia de regresión que detecta errores silenciosos que la
//! tolerancia no vería, por ejemplo un bit bajo de la mantisa cambiado. Como la aritmética es
//! IEEE 754 básica sin contracción a FMA, el valor es idéntico en cualquier CPU y con cualquier
//! número de hilos. Generada con `gugolpi radical --size <N> --json` y guardada en
//! `data/radical_reference.json`; cambiar `newton_sqrt` exige regenerarla y subir
//! `SCORE_VERSION`.

use std::sync::OnceLock;

use serde::Deserialize;

const JSON: &str = include_str!("../../data/radical_reference.json");

#[derive(Debug, Deserialize)]
struct Table {
    sizes: Vec<Entry>,
}

/// Una entrada de la tabla.
#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    /// Etiqueta (`32M`).
    pub label: String,
    /// Límite N.
    pub n: u64,
    /// Suma módulo 2^64 de los bits de cada raíz, en hexadecimal de 16 dígitos.
    pub checksum: String,
}

fn table() -> &'static [Entry] {
    static TABLE: OnceLock<Vec<Entry>> = OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str::<Table>(JSON)
            .map(|t| t.sizes)
            .unwrap_or_default()
    })
}

/// Todas las entradas.
pub fn entries() -> &'static [Entry] {
    table()
}

/// Checksum esperado para `n`, si hay referencia.
pub fn checksum_for(n: u64) -> Option<&'static str> {
    table()
        .iter()
        .find(|e| e.n == n)
        .map(|e| e.checksum.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_official_sizes() {
        for label in crate::config::Module::Radical.official_sizes() {
            let size = crate::config::Module::Radical
                .parse_size(label)
                .expect("size");
            assert!(
                checksum_for(size.value).is_some(),
                "falta referencia para {label}"
            );
        }
        assert!(entries().iter().all(|e| e.checksum.len() == 16));
    }
}
