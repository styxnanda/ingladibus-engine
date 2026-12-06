//! Integer fixed-point types for persistent state (docs/03 §4, ADR-005).

use std::fmt;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

use serde::{Deserialize, Serialize};

/// A raw value was outside the valid range of the target type.
///
/// Returned by `TryFrom` and by deserialization, so corrupt saves and content
/// produce an error instead of an invalid value.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub struct OutOfRange;

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("value out of range")
    }
}

impl std::error::Error for OutOfRange {}

/// `0..=1000` representing `0.0..=1.0`. Used for needs, traits, health, affinity magnitudes.
///
/// The field is private so the range invariant always holds. Construct with
/// [`Permille::new`] (clamps) or `TryFrom<u16>` (rejects).
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
#[serde(try_from = "u16", into = "u16")]
pub struct Permille(u16);

impl Permille {
    /// Largest raw value.
    pub const MAX_RAW: u16 = 1000;
    /// `0.0`.
    pub const ZERO: Permille = Permille(0);
    /// `1.0`.
    pub const ONE: Permille = Permille(Self::MAX_RAW);

    /// Clamp `raw` into `0..=1000`.
    #[must_use]
    pub const fn new(raw: u16) -> Permille {
        if raw > Self::MAX_RAW {
            Permille(Self::MAX_RAW)
        } else {
            Permille(raw)
        }
    }

    /// The raw value, always in `0..=1000`.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// Add, clamping at 1000.
    #[must_use]
    pub const fn saturating_add(self, rhs: Permille) -> Permille {
        // Both operands are <= 1000, so the u16 sum cannot overflow.
        Permille::new(self.0 + rhs.0)
    }

    /// Subtract, clamping at 0.
    #[must_use]
    pub const fn saturating_sub(self, rhs: Permille) -> Permille {
        Permille(self.0.saturating_sub(rhs.0))
    }
}

impl TryFrom<u16> for Permille {
    type Error = OutOfRange;
    fn try_from(raw: u16) -> Result<Self, OutOfRange> {
        if raw <= Self::MAX_RAW {
            Ok(Permille(raw))
        } else {
            Err(OutOfRange)
        }
    }
}

impl From<Permille> for u16 {
    fn from(p: Permille) -> u16 {
        p.0
    }
}

/// `-1000..=1000` representing `-1.0..=1.0`. Used for affinity and mood.
///
/// The field is private so the range invariant always holds. Construct with
/// [`SPermille::new`] (clamps) or `TryFrom<i16>` (rejects).
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
#[serde(try_from = "i16", into = "i16")]
pub struct SPermille(i16);

impl SPermille {
    /// Largest raw magnitude.
    pub const MAX_RAW: i16 = 1000;
    /// `-1.0`.
    pub const MIN: SPermille = SPermille(-Self::MAX_RAW);
    /// `0.0`.
    pub const ZERO: SPermille = SPermille(0);
    /// `1.0`.
    pub const MAX: SPermille = SPermille(Self::MAX_RAW);

    /// Clamp `raw` into `-1000..=1000`.
    #[must_use]
    pub const fn new(raw: i16) -> SPermille {
        if raw > Self::MAX_RAW {
            SPermille(Self::MAX_RAW)
        } else if raw < -Self::MAX_RAW {
            SPermille(-Self::MAX_RAW)
        } else {
            SPermille(raw)
        }
    }

    /// The raw value, always in `-1000..=1000`.
    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }

    /// Add, clamping to the valid range.
    #[must_use]
    pub const fn saturating_add(self, rhs: SPermille) -> SPermille {
        // Both operands are within +-1000, so the i16 sum cannot overflow.
        SPermille::new(self.0 + rhs.0)
    }

    /// Subtract, clamping to the valid range.
    #[must_use]
    pub const fn saturating_sub(self, rhs: SPermille) -> SPermille {
        SPermille::new(self.0 - rhs.0)
    }
}

impl Neg for SPermille {
    type Output = SPermille;
    fn neg(self) -> SPermille {
        // The range is symmetric, so negation stays in range.
        SPermille(-self.0)
    }
}

impl TryFrom<i16> for SPermille {
    type Error = OutOfRange;
    fn try_from(raw: i16) -> Result<Self, OutOfRange> {
        if (-Self::MAX_RAW..=Self::MAX_RAW).contains(&raw) {
            Ok(SPermille(raw))
        } else {
            Err(OutOfRange)
        }
    }
}

impl From<SPermille> for i16 {
    fn from(p: SPermille) -> i16 {
        p.0
    }
}

/// Money in the smallest currency unit. Every operation saturates; none can panic or wrap.
#[derive(
    Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Default, Serialize, Deserialize,
)]
pub struct Money(pub i64);

impl Money {
    /// No money.
    pub const ZERO: Money = Money(0);

    /// Add, saturating at the `i64` bounds.
    #[must_use]
    pub const fn saturating_add(self, rhs: Money) -> Money {
        Money(self.0.saturating_add(rhs.0))
    }

    /// Subtract, saturating at the `i64` bounds.
    #[must_use]
    pub const fn saturating_sub(self, rhs: Money) -> Money {
        Money(self.0.saturating_sub(rhs.0))
    }

    /// Multiply by an integer factor, saturating at the `i64` bounds.
    #[must_use]
    pub const fn saturating_mul(self, factor: i64) -> Money {
        Money(self.0.saturating_mul(factor))
    }

    /// Negate; `i64::MIN` saturates to `i64::MAX`.
    #[must_use]
    pub const fn saturating_neg(self) -> Money {
        Money(self.0.saturating_neg())
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        self.saturating_add(rhs)
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        self.saturating_sub(rhs)
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        self.saturating_neg()
    }
}

impl AddAssign for Money {
    fn add_assign(&mut self, rhs: Money) {
        *self = *self + rhs;
    }
}

impl SubAssign for Money {
    fn sub_assign(&mut self, rhs: Money) {
        *self = *self - rhs;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn permille_clamps_and_rejects() {
        assert_eq!(Permille::new(0).get(), 0);
        assert_eq!(Permille::new(1000).get(), 1000);
        assert_eq!(Permille::new(1001).get(), 1000);
        assert_eq!(Permille::new(u16::MAX), Permille::ONE);
        assert_eq!(Permille::try_from(1000), Ok(Permille::ONE));
        assert_eq!(Permille::try_from(1001), Err(OutOfRange));
        assert_eq!(Permille::default(), Permille::ZERO);
    }

    #[test]
    fn permille_arithmetic_edges() {
        assert_eq!(Permille::ONE.saturating_add(Permille::ONE), Permille::ONE);
        assert_eq!(Permille::ZERO.saturating_sub(Permille::ONE), Permille::ZERO);
        assert_eq!(
            Permille::new(300).saturating_add(Permille::new(200)),
            Permille::new(500)
        );
        assert_eq!(
            Permille::new(300).saturating_sub(Permille::new(200)),
            Permille::new(100)
        );
    }

    #[test]
    fn spermille_clamps_and_rejects() {
        assert_eq!(SPermille::new(i16::MIN), SPermille::MIN);
        assert_eq!(SPermille::new(i16::MAX), SPermille::MAX);
        assert_eq!(SPermille::new(-1000).get(), -1000);
        assert_eq!(SPermille::try_from(-1001), Err(OutOfRange));
        assert_eq!(SPermille::try_from(1001), Err(OutOfRange));
        assert_eq!(SPermille::try_from(-1000), Ok(SPermille::MIN));
        assert_eq!(-SPermille::MIN, SPermille::MAX);
        assert_eq!(
            SPermille::MAX.saturating_add(SPermille::MAX),
            SPermille::MAX
        );
        assert_eq!(
            SPermille::MIN.saturating_sub(SPermille::MAX),
            SPermille::MIN
        );
    }

    #[test]
    fn money_saturates() {
        assert_eq!(Money(i64::MAX) + Money(1), Money(i64::MAX));
        assert_eq!(Money(i64::MIN) - Money(1), Money(i64::MIN));
        assert_eq!(-Money(i64::MIN), Money(i64::MAX));
        assert_eq!(Money(i64::MAX).saturating_mul(2), Money(i64::MAX));
        assert_eq!(Money(i64::MIN).saturating_mul(-1), Money(i64::MAX));
        let mut m = Money(10);
        m += Money(5);
        m -= Money(20);
        assert_eq!(m, Money(-5));
    }

    #[test]
    fn serde_round_trip_and_rejection() {
        assert_eq!(serde_json::to_string(&Permille::new(250)).unwrap(), "250");
        assert_eq!(
            serde_json::from_str::<Permille>("250").unwrap(),
            Permille::new(250)
        );
        assert!(serde_json::from_str::<Permille>("1001").is_err());
        assert!(serde_json::from_str::<Permille>("-1").is_err());
        assert_eq!(
            serde_json::from_str::<SPermille>("-1000").unwrap(),
            SPermille::MIN
        );
        assert!(serde_json::from_str::<SPermille>("1001").is_err());
        assert!(serde_json::from_str::<SPermille>("-1001").is_err());
        assert_eq!(serde_json::to_string(&Money(-7)).unwrap(), "-7");
        assert_eq!(serde_json::from_str::<Money>("-7").unwrap(), Money(-7));
    }

    fn clamp_model(v: i128, lo: i128, hi: i128) -> i128 {
        v.clamp(lo, hi)
    }

    proptest! {
        #[test]
        fn permille_new_always_in_range(raw in any::<u16>()) {
            let p = Permille::new(raw);
            prop_assert!(p.get() <= 1000);
            prop_assert_eq!(i32::from(p.get()), i32::from(raw).min(1000));
        }

        #[test]
        fn permille_ops_stay_in_range(a in any::<u16>(), b in any::<u16>()) {
            let (a, b) = (Permille::new(a), Permille::new(b));
            let sum = a.saturating_add(b);
            let diff = a.saturating_sub(b);
            prop_assert!(sum.get() <= 1000);
            prop_assert!(diff.get() <= 1000);
            prop_assert_eq!(i32::from(sum.get()), (i32::from(a.get()) + i32::from(b.get())).min(1000));
            prop_assert_eq!(i32::from(diff.get()), (i32::from(a.get()) - i32::from(b.get())).max(0));
        }

        #[test]
        fn permille_try_from_matches_range(raw in any::<u16>()) {
            prop_assert_eq!(Permille::try_from(raw).is_ok(), raw <= 1000);
        }

        #[test]
        fn permille_serde_round_trip(raw in 0u16..=1000) {
            let p = Permille::new(raw);
            let json = serde_json::to_string(&p).unwrap();
            prop_assert_eq!(serde_json::from_str::<Permille>(&json).unwrap(), p);
        }

        #[test]
        fn permille_deserialize_never_yields_invalid(raw in any::<i64>()) {
            if let Ok(p) = serde_json::from_str::<Permille>(&raw.to_string()) {
                prop_assert!(p.get() <= 1000);
            }
        }

        #[test]
        fn spermille_new_always_in_range(raw in any::<i16>()) {
            let p = SPermille::new(raw);
            prop_assert!((-1000..=1000).contains(&p.get()));
            prop_assert_eq!(i32::from(p.get()), i32::from(raw).clamp(-1000, 1000));
        }

        #[test]
        fn spermille_ops_stay_in_range(a in any::<i16>(), b in any::<i16>()) {
            let (a, b) = (SPermille::new(a), SPermille::new(b));
            for r in [a.saturating_add(b), a.saturating_sub(b), -a] {
                prop_assert!((-1000..=1000).contains(&r.get()));
            }
            prop_assert_eq!(
                i32::from(a.saturating_add(b).get()),
                (i32::from(a.get()) + i32::from(b.get())).clamp(-1000, 1000)
            );
            prop_assert_eq!(i32::from((-a).get()), -i32::from(a.get()));
        }

        #[test]
        fn spermille_serde_round_trip(raw in -1000i16..=1000) {
            let p = SPermille::new(raw);
            let json = serde_json::to_string(&p).unwrap();
            prop_assert_eq!(serde_json::from_str::<SPermille>(&json).unwrap(), p);
        }

        #[test]
        fn money_ops_match_wide_model(a in any::<i64>(), b in any::<i64>(), k in any::<i64>()) {
            let (lo, hi) = (i128::from(i64::MIN), i128::from(i64::MAX));
            let (wa, wb, wk) = (i128::from(a), i128::from(b), i128::from(k));
            prop_assert_eq!(i128::from((Money(a) + Money(b)).0), clamp_model(wa + wb, lo, hi));
            prop_assert_eq!(i128::from((Money(a) - Money(b)).0), clamp_model(wa - wb, lo, hi));
            prop_assert_eq!(i128::from(Money(a).saturating_mul(k).0), clamp_model(wa * wk, lo, hi));
            prop_assert_eq!(i128::from((-Money(a)).0), clamp_model(-wa, lo, hi));
        }

        #[test]
        fn money_serde_round_trip(a in any::<i64>()) {
            let json = serde_json::to_string(&Money(a)).unwrap();
            prop_assert_eq!(serde_json::from_str::<Money>(&json).unwrap(), Money(a));
        }
    }
}
