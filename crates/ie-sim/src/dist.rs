//! Random draws on top of a `ChaCha8Rng` stream. Only `+ - * /`, `sqrt` and `libm`.

use ie_types::rng::Rng;

/// Uniform in `[0, 1)` with 53 bits of precision (exactly representable).
pub fn unit(rng: &mut impl Rng) -> f64 {
    (rng.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
}

/// True with probability `p`.
pub fn chance(rng: &mut impl Rng, p: f64) -> bool {
    unit(rng) < p
}

/// Uniform in `0..n` (`n > 0`), by multiply-shift.
pub fn below(rng: &mut impl Rng, n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    ((u128::from(rng.next_u64()) * u128::from(n)) >> 64) as u64
}

/// Uniform index into a slice of length `len` (`len > 0`).
pub fn index(rng: &mut impl Rng, len: usize) -> usize {
    usize::try_from(below(rng, len as u64)).unwrap_or(0)
}

/// Normal draw by Box-Muller, using `libm` for the transcendental functions.
pub fn normal(rng: &mut impl Rng, mean: f64, sd: f64) -> f64 {
    let u1 = 1.0 - unit(rng); // (0, 1]
    let u2 = unit(rng);
    let r = (-2.0 * libm::log(u1)).sqrt();
    mean + sd * r * libm::cos(2.0 * std::f64::consts::PI * u2)
}

/// Round to `u16`, clamped to `0..=1000`.
pub fn to_permille(v: f64) -> u16 {
    if v.is_nan() {
        return 0;
    }
    v.round().clamp(0.0, 1000.0) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use ie_types::rng::{Purpose, stream};

    #[test]
    fn unit_is_in_range_and_roughly_uniform() {
        let mut rng = stream(1, Purpose::Genetics, 1, 1);
        let draws: Vec<f64> = (0..10_000).map(|_| unit(&mut rng)).collect();
        assert!(draws.iter().all(|&x| (0.0..1.0).contains(&x)));
        let mean = draws.iter().sum::<f64>() / 10_000.0;
        assert!((mean - 0.5).abs() < 0.02, "mean {mean}");
    }

    #[test]
    fn normal_has_requested_moments() {
        let mut rng = stream(2, Purpose::Genetics, 1, 1);
        let xs: Vec<f64> = (0..20_000)
            .map(|_| normal(&mut rng, 500.0, 100.0))
            .collect();
        let mean = xs.iter().sum::<f64>() / 20_000.0;
        let var = xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / 20_000.0;
        assert!((mean - 500.0).abs() < 3.0, "mean {mean}");
        assert!((var.sqrt() - 100.0).abs() < 3.0, "sd {}", var.sqrt());
    }

    #[test]
    fn below_stays_in_range() {
        let mut rng = stream(3, Purpose::Genetics, 1, 1);
        assert!((0..1000).all(|_| below(&mut rng, 7) < 7));
        assert_eq!(below(&mut rng, 0), 0);
        assert_eq!(below(&mut rng, 1), 0);
    }

    #[test]
    fn permille_conversion_clamps() {
        assert_eq!(to_permille(-5.0), 0);
        assert_eq!(to_permille(1200.4), 1000);
        assert_eq!(to_permille(499.6), 500);
        assert_eq!(to_permille(f64::NAN), 0);
    }
}
