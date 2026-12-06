//! Sim thread, command channel and view publishing (docs/01 §5).

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod budget;
mod host;

pub use budget::WallBudget;
pub use host::{Host, HostEvent, Persistence};
