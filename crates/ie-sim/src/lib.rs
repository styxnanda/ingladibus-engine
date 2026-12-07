//! Deterministic simulation core: pure library, no IO, no clock (docs/03).

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod decide;
pub mod dist;
mod env;
pub mod genetics;
mod invariants;
mod lookup;
pub mod model;
pub mod mortality;
pub mod scheduler;
pub mod sim;
mod social;
mod story;
mod views;
mod world;

pub use model::{HistoricalPerson, Household, Person, SimError, SimEvent, Stats, WorldSnapshot};
pub use scheduler::{AdvanceResult, Budget, EventQueue, QueueState, Scheduled, Token, Unlimited};
pub use sim::{KINSHIP_ONE, Simulation};
