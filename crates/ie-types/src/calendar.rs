//! Calendar conversion: ticks to a human date (docs/03 §1). A pure function; the engine
//! itself only stores ticks.

use serde::{Deserialize, Serialize};

use crate::time::{DAY, HOUR, SimTime};

/// Month lengths of the `base` pack: 12 months x 30 days = 360 days per year.
pub const BASE_MONTH_LENGTHS: [u16; 12] = [30; 12];

/// A pack-defined calendar. Time zero is year 1, month 1, day 1, 00:00.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Calendar {
    month_lengths: Vec<u16>,
}

/// A broken-down simulation date. Year, month and day are 1-based.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct CalDate {
    /// Year, starting at 1.
    pub year: u32,
    /// Month within the year, starting at 1.
    pub month: u16,
    /// Day within the month, starting at 1.
    pub day: u16,
    /// Hour of the day, `0..24`.
    pub hour: u8,
    /// Minute of the hour, `0..60`.
    pub minute: u8,
    /// Day within the year, starting at 0.
    pub day_of_year: u32,
}

impl Calendar {
    /// Build a calendar from month lengths. Needs at least one month, and every month at
    /// least one day.
    #[must_use]
    pub fn new(month_lengths: Vec<u16>) -> Option<Calendar> {
        if month_lengths.is_empty() || month_lengths.contains(&0) {
            return None;
        }
        Some(Calendar { month_lengths })
    }

    /// The `base` pack calendar (360-day year).
    #[must_use]
    pub fn base() -> Calendar {
        Calendar {
            month_lengths: BASE_MONTH_LENGTHS.to_vec(),
        }
    }

    /// Month lengths in days.
    #[must_use]
    pub fn month_lengths(&self) -> &[u16] {
        &self.month_lengths
    }

    /// Days in a year.
    #[must_use]
    pub fn days_per_year(&self) -> u32 {
        self.month_lengths.iter().map(|&d| u32::from(d)).sum()
    }

    /// Ticks in a year.
    #[must_use]
    pub fn ticks_per_year(&self) -> u64 {
        u64::from(self.days_per_year()) * DAY
    }

    /// Convert a time to a date. Years saturate at `u32::MAX` (never reached in practice).
    #[must_use]
    pub fn date(&self, t: SimTime) -> CalDate {
        let days_total = t.0 / DAY;
        let in_day = t.0 % DAY;
        let dpy = u64::from(self.days_per_year());
        let year = u32::try_from(days_total / dpy + 1).unwrap_or(u32::MAX);
        let day_of_year = u32::try_from(days_total % dpy).unwrap_or(0);
        let mut left = day_of_year;
        let (mut month, mut day) = (1u16, 1u16);
        for (i, &len) in self.month_lengths.iter().enumerate() {
            if left < u32::from(len) {
                month = u16::try_from(i + 1).unwrap_or(u16::MAX);
                day = u16::try_from(left + 1).unwrap_or(1);
                break;
            }
            left -= u32::from(len);
        }
        CalDate {
            year,
            month,
            day,
            hour: u8::try_from(in_day / HOUR).unwrap_or(0),
            minute: u8::try_from(in_day % HOUR).unwrap_or(0),
            day_of_year,
        }
    }

    /// The first tick of `year` (1-based). Year 0 is treated as year 1.
    #[must_use]
    pub fn year_start(&self, year: u32) -> SimTime {
        SimTime(u64::from(year.saturating_sub(1)).saturating_mul(self.ticks_per_year()))
    }

    /// Whole years elapsed from `from` to `to` (zero if `to` is not later).
    #[must_use]
    pub fn years_between(&self, from: SimTime, to: SimTime) -> u32 {
        u32::try_from(to.saturating_since(from) / self.ticks_per_year()).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn base_calendar_is_360_days() {
        let c = Calendar::base();
        assert_eq!(c.days_per_year(), 360);
        assert_eq!(c.ticks_per_year(), 360 * 1_440);
    }

    #[test]
    fn epoch_and_boundaries() {
        let c = Calendar::base();
        let d = c.date(SimTime(0));
        assert_eq!((d.year, d.month, d.day, d.hour, d.minute), (1, 1, 1, 0, 0));
        let d = c.date(SimTime(30 * DAY - 1));
        assert_eq!(
            (d.year, d.month, d.day, d.hour, d.minute),
            (1, 1, 30, 23, 59)
        );
        let d = c.date(SimTime(30 * DAY));
        assert_eq!((d.month, d.day), (2, 1));
        let d = c.date(SimTime(360 * DAY));
        assert_eq!((d.year, d.month, d.day, d.day_of_year), (2, 1, 1, 0));
        let d = c.date(SimTime(131 * 360 * DAY + 14 * DAY + 8 * HOUR));
        assert_eq!((d.year, d.day_of_year, d.hour), (132, 14, 8));
    }

    #[test]
    fn uneven_months() {
        let c = Calendar::new(vec![31, 28, 31]).unwrap();
        assert_eq!(c.days_per_year(), 90);
        assert_eq!(c.date(SimTime(31 * DAY)).month, 2);
        assert_eq!(c.date(SimTime(59 * DAY)).month, 3);
        assert_eq!(c.date(SimTime(90 * DAY)).year, 2);
    }

    #[test]
    fn rejects_bad_calendars() {
        assert!(Calendar::new(vec![]).is_none());
        assert!(Calendar::new(vec![30, 0]).is_none());
    }

    #[test]
    fn year_helpers() {
        let c = Calendar::base();
        assert_eq!(c.year_start(1), SimTime(0));
        assert_eq!(c.year_start(3), SimTime(2 * 360 * DAY));
        assert_eq!(c.years_between(SimTime(0), SimTime(360 * DAY * 5 + 1)), 5);
        assert_eq!(c.years_between(SimTime(10), SimTime(5)), 0);
    }

    proptest! {
        #[test]
        fn date_is_always_in_range(t in any::<u64>(), months in prop::collection::vec(1u16..=60, 1..16)) {
            let c = Calendar::new(months.clone()).unwrap();
            let d = c.date(SimTime(t));
            prop_assert!(d.year >= 1);
            prop_assert!(usize::from(d.month) >= 1 && usize::from(d.month) <= months.len());
            prop_assert!(d.day >= 1 && d.day <= months[usize::from(d.month) - 1]);
            prop_assert!(d.hour < 24 && d.minute < 60);
            prop_assert!(d.day_of_year < c.days_per_year());
        }

        #[test]
        fn dates_are_monotonic(a in 0u64..1_000_000_000, b in 0u64..1_000_000_000) {
            let c = Calendar::base();
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            let (dl, dh) = (c.date(SimTime(lo)), c.date(SimTime(hi)));
            prop_assert!((dl.year, dl.month, dl.day, dl.hour, dl.minute) <= (dh.year, dh.month, dh.day, dh.hour, dh.minute));
        }
    }
}
