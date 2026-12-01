//! Multiplicación de [`Fixed`] por convolución FFT en `f64`, con control del error de redondeo.
//!
//! Dos números de `n` limbs se multiplican empaquetando uno en la parte real y otro en la
//! imaginaria de una sola FFT compleja (truco "dos por uno"); el cuadrado usa una sola
//! transformada directa. Los limbs se convierten a dígitos balanceados en `[-5000, 5000)` antes
//! de transformar, para que los coeficientes se cancelen y el error de redondeo quede muy por
//! debajo del límite. Tras la inversa, cada coeficiente debe ser casi entero: la distancia al
//! entero más cercano es el error de redondeo, y su máximo se conserva para la verificación
//! (SuperPi lo llamaba "not exact in round").

use super::complex::Complex;
use super::fft::FftPlan;
use super::fixed::{BASE, Fixed};
use crate::error::{Error, Result};

/// Multiplicador con plan de FFT y búferes reutilizables.
///
/// Guarda un único plan, el del mayor tamaño visto: su tabla de twiddles sirve para todos los
/// tamaños menores. Los búferes de dígitos balanceados y de la transformada se reutilizan entre
/// llamadas, así que en régimen estacionario una multiplicación sólo reserva el resultado.
#[derive(Debug, Default)]
pub struct Multiplier {
    plan: Option<FftPlan>,
    buf: Vec<Complex>,
    a_digits: Vec<i32>,
    b_digits: Vec<i32>,
    max_error: f64,
}

impl Multiplier {
    /// Multiplicador vacío; los planes se crean bajo demanda.
    pub fn new() -> Self {
        Self::default()
    }

    /// Mayor error de redondeo visto en cualquier coeficiente desde la creación.
    pub fn max_error(&self) -> f64 {
        self.max_error
    }

    /// Producto truncado a `len` limbs. Los operandos se truncan a `len` limbs antes de
    /// multiplicar.
    pub fn mul(&mut self, a: &Fixed, b: &Fixed, len: usize) -> Result<Fixed> {
        self.product(a, Some(b), len)
    }

    /// Cuadrado truncado a `len` limbs.
    pub fn square(&mut self, a: &Fixed, len: usize) -> Result<Fixed> {
        self.product(a, None, len)
    }

    fn product(&mut self, a: &Fixed, b: Option<&Fixed>, len: usize) -> Result<Fixed> {
        let len = len.max(1);
        let Some(a_offset) = balance_into(a.limbs(), len, &mut self.a_digits) else {
            return Ok(Fixed::zero(len));
        };
        let (b_digits, b_offset) = match b {
            Some(b) => {
                let Some(offset) = balance_into(b.limbs(), len, &mut self.b_digits) else {
                    return Ok(Fixed::zero(len));
                };
                (self.b_digits.as_slice(), offset)
            }
            None => (self.a_digits.as_slice(), a_offset),
        };
        let a_digits = self.a_digits.as_slice();
        let conv_len = a_digits.len() + b_digits.len() - 1;
        let n = conv_len.next_power_of_two().max(2);

        let plan = self.plan.get_or_insert_with(|| FftPlan::new(n));
        if plan.len() < n {
            *plan = FftPlan::new(n);
        }

        let buf = &mut self.buf;
        buf.clear();
        buf.resize(n, Complex::default());
        for (slot, &re) in buf.iter_mut().zip(a_digits) {
            slot.re = f64::from(re);
        }
        if b.is_some() {
            for (slot, &im) in buf.iter_mut().zip(b_digits) {
                slot.im = f64::from(im);
            }
        }
        plan.forward(buf);
        if b.is_some() {
            pointwise_two_for_one(buf);
        } else {
            for x in buf.iter_mut() {
                *x = *x * *x;
            }
        }
        plan.inverse(buf);

        // Redondeo, error y acarreo con signo desde el coeficiente menos significativo, escrito
        // directamente en su limb: el coeficiente `k` pesa BASE^-(shift + k + 1) y el acarreo
        // final BASE^-shift.
        let base = i64::from(BASE);
        let shift = a_offset + b_offset - 1;
        let mut limbs = vec![0_u32; len];
        let mut carry = 0_i64;
        let mut worst = 0.0_f64;
        let mut place = |position: isize, value: u32| -> Result<()> {
            if position < 0 {
                if value != 0 {
                    return Err(Error::Internal(
                        "la parte entera del producto no cabe en un limb".to_owned(),
                    ));
                }
            } else if let Some(slot) = limbs.get_mut(position as usize) {
                *slot = value;
            }
            Ok(())
        };
        for k in (0..conv_len).rev() {
            let c = buf[k].re;
            let rounded = c.round();
            worst = worst.max((c - rounded).abs());
            let value = rounded as i64 + carry;
            place(shift + k.cast_signed() + 1, value.rem_euclid(base) as u32)?;
            carry = value.div_euclid(base);
        }
        self.max_error = self.max_error.max(worst);
        if !(0..base).contains(&carry) {
            return Err(Error::Internal(
                "desbordamiento en la multiplicación".to_owned(),
            ));
        }
        place(shift, carry as u32)?;
        Ok(Fixed::from_limbs(limbs))
    }
}

/// Convierte los `len` primeros limbs a dígitos balanceados en `[-BASE/2, BASE/2)`, sin ceros
/// iniciales ni finales, y los deja en `out`. Devuelve el `offset` tal que el valor es
/// `Σ out[i] · BASE^-(offset + i)`, o `None` si el número es cero.
///
/// Con dígitos balanceados los coeficientes de la convolución se cancelan en vez de acumularse,
/// y el error de redondeo de la FFT baja varios órdenes de magnitud respecto a los dígitos en
/// `[0, BASE)` (ADR-0005).
fn balance_into(limbs: &[u32], len: usize, out: &mut Vec<i32>) -> Option<isize> {
    let slice = &limbs[..limbs.len().min(len)];
    let half = (BASE / 2).cast_signed();
    let base = BASE.cast_signed();
    // `out[0]` recoge el acarreo que sale por arriba; pesa BASE^1.
    out.clear();
    out.resize(slice.len() + 1, 0);
    let mut carry = 0_i32;
    for i in (0..slice.len()).rev() {
        let mut d = slice[i].cast_signed() + carry;
        if d >= half {
            d -= base;
            carry = 1;
        } else {
            carry = 0;
        }
        out[i + 1] = d;
    }
    out[0] = carry;
    let leading = out.iter().take_while(|&&d| d == 0).count();
    if leading == out.len() {
        out.clear();
        return None;
    }
    let trailing = out.iter().rev().take_while(|&&d| d == 0).count();
    out.truncate(out.len() - trailing);
    out.drain(..leading);
    Some(leading.cast_signed() - 1)
}

/// Separa los espectros de las dos secuencias reales empaquetadas y deja su producto en `buf`.
fn pointwise_two_for_one(buf: &mut [Complex]) {
    let n = buf.len();
    for k in 0..=n / 2 {
        let j = (n - k) % n;
        let xk = buf[k];
        let xj = buf[j];
        let a = (xk + xj.conj()).scale(0.5);
        let b = (xk - xj.conj()).mul_neg_i().scale(0.5);
        let c = a * b;
        buf[k] = c;
        buf[j] = c.conj();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;
    use proptest::prelude::*;

    fn schoolbook(a: &[u32], b: &[u32]) -> Vec<u32> {
        // Producto exacto de dos números de punto fijo con la misma convención de limbs.
        let mut acc = vec![0_u128; a.len() + b.len()];
        for (i, &x) in a.iter().enumerate() {
            for (j, &y) in b.iter().enumerate() {
                acc[i + j + 1] += u128::from(x) * u128::from(y);
            }
        }
        let mut carry = 0_u128;
        for v in acc.iter_mut().rev() {
            let cur = *v + carry;
            *v = cur % u128::from(BASE);
            carry = cur / u128::from(BASE);
        }
        acc.iter().map(|&v| v as u32).collect()
    }

    fn pseudo_random_limbs(len: usize, seed: u64, first: u32) -> Vec<u32> {
        let mut state = seed;
        let mut limbs: Vec<u32> = (0..len)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                ((state >> 33) % u64::from(BASE)) as u32
            })
            .collect();
        limbs[0] = first;
        limbs
    }

    #[test]
    fn matches_schoolbook_product() {
        let mut m = Multiplier::new();
        for &len in &[2_usize, 3, 7, 16, 100, 1000] {
            let a = pseudo_random_limbs(len, 1, 3);
            let b = pseudo_random_limbs(len, 2, 1);
            let want = schoolbook(&a, &b);
            let got = m
                .mul(&Fixed::from_limbs(a), &Fixed::from_limbs(b), len)
                .expect("mul");
            assert_eq!(got.limbs(), &want[1..=len], "len = {len}");
        }
        assert!(m.max_error() < 1e-3);
    }

    #[test]
    fn square_matches_schoolbook() {
        let mut m = Multiplier::new();
        for &len in &[1_usize, 5, 64, 513] {
            let a = pseudo_random_limbs(len, 9, 2);
            let want = schoolbook(&a, &a);
            let got = m.square(&Fixed::from_limbs(a), len).expect("square");
            assert_eq!(got.limbs(), &want[1..=len], "len = {len}");
        }
    }

    #[test]
    fn leading_zeros_keep_weights() {
        let mut m = Multiplier::new();
        // 0.0001 × 0.0001 = 0.00000001 → limb índice 2.
        let a = Fixed::from_limbs(vec![0, 1, 0, 0]);
        let got = m.mul(&a, &a, 4).expect("mul");
        assert_eq!(got.limbs(), &[0, 0, 1, 0]);
        // 2 × 0.5 = 1.
        let two = Fixed::from_u32(2, 3);
        let half = Fixed::from_limbs(vec![0, 5000, 0]);
        assert_eq!(m.mul(&two, &half, 3).expect("mul").limbs(), &[1, 0, 0]);
        // Multiplicar por cero da cero con la longitud pedida.
        assert_eq!(
            m.mul(&two, &Fixed::zero(2), 3).expect("mul"),
            Fixed::zero(3)
        );
    }

    #[test]
    fn balanced_operand_preserves_value() {
        let mut out = Vec::new();
        // 1.9999 → dígitos balanceados [2, -1] con offset 0.
        assert_eq!(balance_into(&[1, 9999], 2, &mut out), Some(0));
        assert_eq!(out, vec![2, -1]);
        // 0.0000 5000 → [0, 0, 5000] → balanceado [0, 1, -5000] → [1, -5000] con offset 1.
        assert_eq!(balance_into(&[0, 0, 5000], 3, &mut out), Some(1));
        assert_eq!(out, vec![1, -5000]);
        assert_eq!(balance_into(&[0, 0, 0], 3, &mut out), None);
        assert_eq!(out.len(), 0);
    }

    #[test]
    fn integer_overflow_is_an_error() {
        let mut m = Multiplier::new();
        let big = Fixed::from_u32(9999, 2);
        assert!(m.mul(&big, &big, 2).is_err());
    }

    #[test]
    fn longer_operands_are_truncated_to_len() {
        let mut m = Multiplier::new();
        let a = Fixed::from_limbs(vec![1, 5000, 1234, 5678]);
        let got = m.mul(&a, &a, 2).expect("mul");
        // Sólo se usan [1, 5000]: 1.5² = 2.25.
        assert_eq!(got.limbs(), &[2, 2500]);
    }

    /// Valor entero `Σ limbs[i] · BASE^(len-1-i)` para comparar con `num-bigint`.
    fn to_biguint(limbs: &[u32]) -> BigUint {
        limbs.iter().fold(BigUint::ZERO, |acc, &l| acc * BASE + l)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// El producto truncado coincide con el de `num-bigint` en todos los limbs conservados.
        #[test]
        fn product_matches_num_bigint(
            a in proptest::collection::vec(0_u32..BASE, 1..200),
            b in proptest::collection::vec(0_u32..BASE, 1..200),
            small_int in 0_u32..70,
        ) {
            let len = a.len().max(b.len());
            let mut a = a;
            let mut b = b;
            a.resize(len, 0);
            b.resize(len, 0);
            // Parte entera pequeña para que el producto quepa en un limb (70² < 10^4).
            a[0] = small_int;
            b[0] = small_int / 2;
            let exact = to_biguint(&a) * to_biguint(&b);
            // El producto exacto en limbs base 10^4, de mayor a menor peso, con 2·len − 1 limbs
            // (el primero pesa BASE^(len−1)·BASE^(len−1) relativo a la escala de los operandos).
            let total = 2 * len - 1;
            let decimal = exact.to_string();
            let padded = format!("{decimal:0>width$}", width = total * 4);
            let digits: Vec<u32> = padded
                .as_bytes()
                .chunks(4)
                .map(|chunk| std::str::from_utf8(chunk).expect("ascii").parse().expect("limb"))
                .collect();
            prop_assert_eq!(digits.len(), total, "el producto no cabe en la escala");
            let want: Vec<u32> = digits[..len].to_vec();
            let mut m = Multiplier::new();
            let got = m
                .mul(&Fixed::from_limbs(a), &Fixed::from_limbs(b), len)
                .expect("mul");
            prop_assert_eq!(got.limbs(), want.as_slice());
            prop_assert!(m.max_error() < 1e-3);
        }
    }
}
