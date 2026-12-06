//! Core value types: IDs, time, fixed-point numbers (docs/03 §1, §4).
//!
//! Pure data and arithmetic. No IO, no clock, no floats, no platform-sized integers.
//! Randomness comes only from [`rng::stream`].

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod calendar;
pub mod filename;
mod ids;
mod numeric;
pub mod paths;
pub mod rng;
mod time;

pub use calendar::{BASE_MONTH_LENGTHS, CalDate, Calendar};
pub use filename::{sanitize_filename, unique_filename};
pub use ids::{HouseholdId, LocationId, NameId, PersonId, StageId};
pub use numeric::{Money, OutOfRange, Permille, SPermille};
pub use paths::{IePaths, NoHomeDirectory, ie_paths};
pub use time::{DAY, DEFAULT_DAYS_PER_YEAR, DurationError, HOUR, MINUTE, SimTime, parse_duration};
