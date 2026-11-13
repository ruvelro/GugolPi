//! Benchmarks de regresión de los tres kernels. Un cambio > 5 % exige entrada en el changelog y,
//! si toca la carga, subir `SCORE_VERSION`. Ejecutar con `cargo bench -p gugolpi-core`.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use criterion::{Criterion, criterion_group, criterion_main};
use gugolpi_core::bignum::{Fixed, Multiplier};
use gugolpi_core::radical::newton_sqrt;
use gugolpi_core::zeta::count_primes;

fn fft_multiply(c: &mut Criterion) {
    let limbs = 1 << 16; // 262 144 dígitos
    let a = Fixed::from_limbs((0..limbs).map(|i| (i * 7919 % 10_000) as u32).collect());
    let b = Fixed::from_limbs((0..limbs).map(|i| (i * 104_729 % 10_000) as u32).collect());
    let mut m = Multiplier::new();
    c.bench_function("bignum mul 2^16 limbs", |bench| {
        bench.iter(|| m.mul(&a, &b, limbs).expect("mul"));
    });
    c.bench_function("bignum square 2^16 limbs", |bench| {
        bench.iter(|| m.square(&a, limbs).expect("square"));
    });
}

fn radical_newton(c: &mut Criterion) {
    c.bench_function("radical newton 1..100000", |bench| {
        bench.iter(|| {
            (1..=100_000_u64).fold(0_u64, |acc, k| {
                acc.wrapping_add(newton_sqrt(std::hint::black_box(k as f64)).to_bits())
            })
        });
    });
}

fn zeta_sieve(c: &mut Criterion) {
    c.bench_function("zeta sieve 10^7", |bench| {
        bench.iter(|| count_primes(10_000_000));
    });
}

criterion_group!(kernels, fft_multiply, radical_newton, zeta_sieve);
criterion_main!(kernels);
