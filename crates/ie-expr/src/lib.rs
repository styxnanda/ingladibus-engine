//! The pack expression language (docs/08 §3): a small, typed, safe language for conditions,
//! utility inputs and effects. Parsed and type-checked at load time, compiled to a stack
//! bytecode, evaluated against an [`Env`] supplied by the simulation.
//!
//! Numbers are fixed-point `i64` scaled by 1000, so evaluation is exact and portable.
//! A missing person (no partner) is [`Value::Null`], which reads as `false`, `0` or "no symbol".

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod builtins;
mod compile;
mod eval;
mod parse;

pub use builtins::{BUILTINS, Builtin, Kind, find_builtin, markdown_docs};
pub use compile::{Ctx, ExprError, Op, Program, Root, Symbols, compile_effect, compile_expr};
pub use eval::{AssignOp, Env, EvalStats, ListRef, Value, run};
pub use parse::{BinOp, CompKind};

/// Fixed-point scale of numbers.
pub const ONE: i64 = 1000;
/// Most source characters accepted in one expression.
pub const MAX_SOURCE: usize = 2_000;
/// Default comprehension iteration budget per evaluation.
pub const DEFAULT_BUDGET: u32 = 10_000;
