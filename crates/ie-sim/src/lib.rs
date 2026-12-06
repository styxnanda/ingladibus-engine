//! Deterministic simulation core: pure library, no IO, no clock (docs/03).

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod scheduler;

pub use scheduler::{AdvanceResult, Budget, EventQueue, QueueState, Scheduled, Token, Unlimited};
