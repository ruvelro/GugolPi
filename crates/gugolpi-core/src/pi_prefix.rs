//! Referencia de Pi para motores que no garantizan los últimos decimales.
//!
//! Super PI original y el núcleo nativo experimental trabajan sin cifras de guarda, así que sus
//! D decimales no se pueden cotejar con el SHA-256 completo que usa el módulo Pi. Esta tabla
//! guarda, para cada tamaño clásico (16K…32M), el SHA-256 de los D − [`UNCHECKED_TAIL`] primeros
//! decimales, tomados de un run verificado del módulo Pi (`tools/gen_native_pi_reference.py`).

use std::sync::OnceLock;

use serde::Deserialize;

use crate::result::sha256_hex;

const JSON: &str = include_str!("../data/pi_prefix_reference.json");

/// Decimales finales que quedan fuera del cotejo.
pub const UNCHECKED_TAIL: usize = 16;

#[derive(Debug, Deserialize)]
struct Reference {
    sizes: Vec<PrefixEntry>,
}

/// Referencia de un tamaño.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PrefixEntry {
    /// Nombre clásico del tamaño (`1M`).
    pub label: String,
    /// Decimales que calcula ese tamaño.
    pub digits: u64,
    /// Decimales que se cotejan.
    pub checked_digits: usize,
    /// SHA-256 de esos decimales, en hexadecimal minúsculo.
    pub sha256: String,
}

/// Resultado de cotejar unos decimales con la referencia.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrefixCheck {
    /// Los decimales cotejados coinciden.
    Match,
    /// No coinciden.
    Mismatch {
        /// SHA-256 esperado.
        expected: String,
        /// SHA-256 obtenido.
        found: String,
    },
    /// Hay menos decimales de los que se cotejan.
    TooShort {
        /// Decimales recibidos.
        found: usize,
        /// Decimales necesarios.
        needed: usize,
    },
    /// No hay referencia para ese número de decimales.
    NoReference,
}

/// Todas las referencias, de menor a mayor.
pub fn entries() -> &'static [PrefixEntry] {
    static ENTRIES: OnceLock<Vec<PrefixEntry>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        serde_json::from_str::<Reference>(JSON)
            .map(|r| r.sizes)
            .unwrap_or_default()
    })
}

/// La referencia del tamaño que calcula `digits` decimales.
pub fn entry(digits: u64) -> Option<&'static PrefixEntry> {
    entries().iter().find(|e| e.digits == digits)
}

/// Coteja `decimals` (los dígitos tras `3.`, sin separadores) con la referencia del tamaño de
/// `digits` decimales.
pub fn check(decimals: &str, digits: u64) -> PrefixCheck {
    let Some(entry) = entry(digits) else {
        return PrefixCheck::NoReference;
    };
    let Some(prefix) = decimals.get(..entry.checked_digits) else {
        return PrefixCheck::TooShort {
            found: decimals.len(),
            needed: entry.checked_digits,
        };
    };
    let found = sha256_hex(prefix.as_bytes());
    if found == entry.sha256 {
        PrefixCheck::Match
    } else {
        PrefixCheck::Mismatch {
            expected: entry.sha256.clone(),
            found,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_covers_every_classic_size() {
        assert_eq!(entries().len(), 12);
        assert!(entries().iter().all(|e| {
            e.checked_digits + UNCHECKED_TAIL == e.digits as usize && e.sha256.len() == 64
        }));
        assert_eq!(entry(1 << 20).map(|e| e.label.as_str()), Some("1M"));
    }

    #[test]
    fn failures_are_told_apart() {
        assert_eq!(check("1415", 12_345), PrefixCheck::NoReference);
        assert_eq!(
            check("1415", 16_384),
            PrefixCheck::TooShort {
                found: 4,
                needed: 16_368
            }
        );
        assert!(matches!(
            check(&"1".repeat(16_384), 16_384),
            PrefixCheck::Mismatch { .. }
        ));
    }
}
