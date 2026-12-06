//! Terminal client: talks to the simulation only through `ie-host` and `ie-protocol` (docs/09 §4).
//!
//! Sixteen ANSI colors, box-drawing characters, no Ctrl/Alt/F-key shortcuts: everything is a
//! plain key or the `:` command line (docs/16 §4).

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod app;
mod fmt;
mod ui;

pub use app::{App, run};
