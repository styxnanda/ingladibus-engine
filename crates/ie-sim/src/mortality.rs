//! Gompertz-Makeham mortality, sampled by inverse transform (docs/05 §2).
//!
//! Death times are drawn once per person, not rolled daily: find the age where the
//! cumulative hazard reaches `-ln(u) / multiplier`, given survival to the current age.

use ie_content::MortalityDef;
use ie_protocol::DeathCause;

/// Cumulative hazard from birth to `years`, per the pack parameters.
fn cumulative(m: &MortalityDef, years: f64, infant_years: f64) -> f64 {
    let gompertz = if m.b < 1e-12 {
        m.a * years
    } else {
        m.a / m.b * (libm::exp(m.b * years) - 1.0)
    };
    gompertz + m.c * years + m.infant_rate * years.min(infant_years)
}

/// Age in years (fractional) at which a person who has survived to `from_years` dies, given
/// a uniform draw `u` in `(0, 1]` and a hazard multiplier. Capped at the pack's maximum age.
#[must_use]
pub fn sample_death_years(
    m: &MortalityDef,
    ticks_per_year: f64,
    from_years: f64,
    mult: f64,
    u: f64,
) -> f64 {
    let infant_years = m.infant_until as f64 / ticks_per_year;
    let max_years = m.max_age as f64 / ticks_per_year;
    let target = -libm::log(u.clamp(1e-300, 1.0)) / mult.max(1e-9);
    let base = cumulative(m, from_years, infant_years);
    if cumulative(m, max_years, infant_years) - base < target {
        return max_years.max(from_years);
    }
    let (mut lo, mut hi) = (from_years, max_years.max(from_years));
    for _ in 0..64 {
        let mid = (lo + hi) * 0.5;
        if cumulative(m, mid, infant_years) - base < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

/// Which hazard component dominates at `age_years`: the cause of a natural death.
#[must_use]
pub fn dominant_cause(m: &MortalityDef, ticks_per_year: f64, age_years: f64) -> DeathCause {
    let infant_years = m.infant_until as f64 / ticks_per_year;
    let infancy = if age_years < infant_years {
        m.infant_rate
    } else {
        0.0
    };
    let aging = m.a * libm::exp(m.b * age_years);
    if infancy > aging && infancy > m.c {
        DeathCause::Infancy
    } else if aging >= m.c {
        DeathCause::Aging
    } else {
        DeathCause::Background
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dist::unit;
    use ie_types::rng::{Purpose, stream};

    fn def() -> MortalityDef {
        MortalityDef {
            a: 0.0002,
            b: 0.08,
            c: 0.005,
            infant_until: 5 * 518_400,
            infant_rate: 0.08,
            max_age: 110 * 518_400,
            low_health_mult: 3.0,
            frailty_mult: 1.0,
            childbirth_risk: 0.01,
        }
    }

    const TPY: f64 = 518_400.0;

    #[test]
    fn deaths_are_never_in_the_past_and_never_beyond_max_age() {
        let m = def();
        let mut rng = stream(1, Purpose::Mortality, 1, 1);
        for from in [0.0, 10.0, 50.0, 100.0] {
            for _ in 0..500 {
                let y = sample_death_years(&m, TPY, from, 1.0, 1.0 - unit(&mut rng));
                assert!(y >= from && y <= 110.0, "from {from} -> {y}");
            }
        }
    }

    #[test]
    fn life_expectancy_matches_the_analytic_value() {
        // For these parameters e0 is about 39 years (numerical integral of survival).
        let m = def();
        let mut rng = stream(2, Purpose::Mortality, 1, 1);
        let n = 20_000;
        let mean: f64 = (0..n)
            .map(|_| sample_death_years(&m, TPY, 0.0, 1.0, 1.0 - unit(&mut rng)))
            .sum::<f64>()
            / f64::from(n);
        assert!((mean - 39.0).abs() < 1.5, "mean lifespan {mean}");
    }

    #[test]
    fn higher_hazard_multiplier_shortens_lives() {
        let m = def();
        let mean_with = |mult: f64| {
            let mut rng = stream(3, Purpose::Mortality, 1, 1);
            (0..5000)
                .map(|_| sample_death_years(&m, TPY, 16.0, mult, 1.0 - unit(&mut rng)))
                .sum::<f64>()
                / 5000.0
        };
        assert!(mean_with(3.0) < mean_with(1.0) - 5.0);
    }

    #[test]
    fn sampling_is_monotonic_in_u() {
        let m = def();
        let mut last = f64::MAX;
        for i in 1..=100 {
            let y = sample_death_years(&m, TPY, 0.0, 1.0, f64::from(i) / 100.0);
            assert!(y <= last + 1e-9);
            last = y;
        }
    }

    #[test]
    fn causes_follow_the_dominant_component() {
        let m = def();
        assert_eq!(dominant_cause(&m, TPY, 1.0), DeathCause::Infancy);
        assert_eq!(dominant_cause(&m, TPY, 30.0), DeathCause::Background);
        assert_eq!(dominant_cause(&m, TPY, 80.0), DeathCause::Aging);
    }
}
