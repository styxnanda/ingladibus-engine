//! Simulation time and duration parsing (docs/03 §1).

use std::fmt;

use serde::{Deserialize, Serialize};

/// Ticks per simulated minute.
pub const MINUTE: u64 = 1;
/// Ticks per simulated hour.
pub const HOUR: u64 = 60;
/// Ticks per simulated day.
pub const DAY: u64 = 1_440;
/// Year length of the `base` pack calendar (12 months x 30 days). The engine has no
/// built-in calendar: callers pass the pack's value to [`parse_duration`].
pub const DEFAULT_DAYS_PER_YEAR: u32 = 360;

/// Simulation time in ticks. 1 tick = 1 simulated minute.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct SimTime(pub u64);

impl SimTime {
    /// The start of time.
    pub const ZERO: SimTime = SimTime(0);

    /// Advance by `ticks`, saturating at `u64::MAX`.
    #[must_use]
    pub const fn saturating_add(self, ticks: u64) -> SimTime {
        SimTime(self.0.saturating_add(ticks))
    }

    /// Ticks elapsed since `earlier`; zero if `earlier` is not earlier.
    #[must_use]
    pub const fn saturating_since(self, earlier: SimTime) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}

/// Why a duration string was rejected.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum DurationError {
    /// The pack calendar has zero days per year.
    ZeroDaysPerYear,
    /// The string is empty.
    Empty,
    /// The string does not start with an ASCII digit.
    MissingNumber,
    /// The string is only digits.
    MissingUnit,
    /// The unit is not one of `m`, `h`, `d`, `y`.
    UnknownUnit,
    /// A valid unit is followed by more characters (only one unit per string).
    TrailingInput,
    /// The result does not fit in `u64` ticks.
    Overflow,
}

impl fmt::Display for DurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ZeroDaysPerYear => "calendar has zero days per year",
            Self::Empty => "empty duration",
            Self::MissingNumber => "duration must start with a number",
            Self::MissingUnit => "duration is missing a unit (m, h, d or y)",
            Self::UnknownUnit => "unknown duration unit (expected m, h, d or y)",
            Self::TrailingInput => "unexpected characters after the unit",
            Self::Overflow => "duration is too large",
        })
    }
}

impl std::error::Error for DurationError {}

/// Parse a duration such as `"15m"`, `"8h"`, `"3d"` or `"2y"` into ticks.
///
/// Grammar: one or more ASCII digits followed by exactly one lowercase unit
/// (`m` minutes, `h` hours, `d` days, `y` years). No sign, spaces or decimals.
/// A year is `days_per_year` days; the caller passes the pack calendar's value.
/// Never panics.
pub fn parse_duration(s: &str, days_per_year: u32) -> Result<u64, DurationError> {
    if days_per_year == 0 {
        return Err(DurationError::ZeroDaysPerYear);
    }
    if s.is_empty() {
        return Err(DurationError::Empty);
    }
    // Digits are ASCII, so `split` is a char boundary.
    let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (digits, unit) = s.split_at(split);
    if digits.is_empty() {
        return Err(DurationError::MissingNumber);
    }
    if unit.is_empty() {
        return Err(DurationError::MissingUnit);
    }
    let factor = match unit {
        "m" => MINUTE,
        "h" => HOUR,
        "d" => DAY,
        // days_per_year (u32) * DAY always fits in u64.
        "y" => u64::from(days_per_year) * DAY,
        _ if matches!(unit.chars().next(), Some('m' | 'h' | 'd' | 'y')) => {
            return Err(DurationError::TrailingInput);
        }
        _ => return Err(DurationError::UnknownUnit),
    };
    // Only ASCII digits remain, so the sole possible parse failure is overflow.
    let n: u64 = digits.parse().map_err(|_| DurationError::Overflow)?;
    n.checked_mul(factor).ok_or(DurationError::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn constants_are_consistent() {
        assert_eq!(HOUR, 60 * MINUTE);
        assert_eq!(DAY, 24 * HOUR);
    }

    #[test]
    fn parses_examples() {
        assert_eq!(parse_duration("15m", 360), Ok(15));
        assert_eq!(parse_duration("8h", 360), Ok(480));
        assert_eq!(parse_duration("3d", 360), Ok(4_320));
        assert_eq!(parse_duration("2y", 360), Ok(2 * 360 * 1_440));
        assert_eq!(parse_duration("2y", 365), Ok(2 * 365 * 1_440));
        assert_eq!(parse_duration("0d", 360), Ok(0));
        assert_eq!(parse_duration("007h", 360), Ok(420));
        assert_eq!(parse_duration("270d", DEFAULT_DAYS_PER_YEAR), Ok(388_800));
    }

    #[test]
    fn rejects_invalid_input() {
        let cases = [
            ("", DurationError::Empty),
            ("d", DurationError::MissingNumber),
            ("-3d", DurationError::MissingNumber),
            (" 3d", DurationError::MissingNumber),
            ("3", DurationError::MissingUnit),
            ("3w", DurationError::UnknownUnit),
            ("3D", DurationError::UnknownUnit),
            ("3 d", DurationError::UnknownUnit),
            ("3\u{e9}", DurationError::UnknownUnit),
            ("1y6d", DurationError::TrailingInput),
            ("3dd", DurationError::TrailingInput),
            ("1.5d", DurationError::UnknownUnit),
            ("99999999999999999999d", DurationError::Overflow),
            ("18446744073709551615d", DurationError::Overflow),
            ("18446744073709551615h", DurationError::Overflow),
        ];
        for (input, expected) in cases {
            assert_eq!(parse_duration(input, 360), Err(expected), "input {input:?}");
        }
        assert_eq!(parse_duration("3d", 0), Err(DurationError::ZeroDaysPerYear));
        assert_eq!(parse_duration("18446744073709551615m", 360), Ok(u64::MAX));
    }

    #[test]
    fn sim_time_saturates() {
        assert_eq!(SimTime(5).saturating_add(DAY), SimTime(1_445));
        assert_eq!(SimTime(u64::MAX).saturating_add(1), SimTime(u64::MAX));
        assert_eq!(SimTime(10).saturating_since(SimTime(4)), 6);
        assert_eq!(SimTime(4).saturating_since(SimTime(10)), 0);
        assert_eq!(SimTime::ZERO, SimTime(0));
    }

    #[test]
    fn sim_time_serializes_as_plain_number() {
        assert_eq!(serde_json::to_string(&SimTime(9)).unwrap(), "9");
        assert_eq!(serde_json::from_str::<SimTime>("9").unwrap(), SimTime(9));
    }

    proptest! {
        /// Writing `n` + unit and parsing it back matches an exact (u128) model:
        /// Ok when the product fits in u64, `Overflow` otherwise.
        #[test]
        fn round_trips_against_wide_model(
            n in any::<u64>(),
            unit in prop::sample::select(vec!['m', 'h', 'd', 'y']),
            dpy in 1u32..=u32::MAX,
        ) {
            let factor: u128 = match unit {
                'm' => 1,
                'h' => 60,
                'd' => 1_440,
                _ => u128::from(dpy) * 1_440,
            };
            let expected = u128::from(n) * factor;
            let got = parse_duration(&format!("{n}{unit}"), dpy);
            match u64::try_from(expected) {
                Ok(v) => prop_assert_eq!(got, Ok(v)),
                Err(_) => prop_assert_eq!(got, Err(DurationError::Overflow)),
            }
        }

        #[test]
        fn small_values_always_parse(n in 0u64..=1_000_000, dpy in 1u32..=1_000) {
            prop_assert_eq!(parse_duration(&format!("{n}d"), dpy), Ok(n * DAY));
            prop_assert_eq!(parse_duration(&format!("{n}y"), dpy), Ok(n * u64::from(dpy) * DAY));
        }

        #[test]
        fn arbitrary_text_never_panics(s in any::<String>(), dpy in any::<u32>()) {
            let _ = parse_duration(&s, dpy);
        }

        #[test]
        fn digit_and_unit_soup_never_panics(s in "[0-9a-zA-Z .+\\-\u{e9}\u{1F600}]{0,12}", dpy in any::<u32>()) {
            let _ = parse_duration(&s, dpy);
        }

        #[test]
        fn sim_time_arithmetic_never_overflows(a in any::<u64>(), b in any::<u64>()) {
            let t = SimTime(a).saturating_add(b);
            prop_assert!(t.0 >= a);
            prop_assert_eq!(t.0, a.saturating_add(b));
            let _ = SimTime(a).saturating_since(SimTime(b));
        }
    }
}
