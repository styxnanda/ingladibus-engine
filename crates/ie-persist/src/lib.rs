//! Saving and loading: snapshot files and the SQLite event log (docs/10).
//!
//! Save files are untrusted input: sizes are capped, hashes verified, and every failure is a
//! typed [`PersistError`], never a panic.

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod error;
mod log;
mod snapshot;
mod store;

pub use error::PersistError;
pub use log::{EventLog, read_commands, read_legend};
pub use snapshot::{SnapshotHeader, read_header, read_snapshot, write_snapshot};
pub use store::{SAVE_FILE, WORLD_DB, WorldStore};
