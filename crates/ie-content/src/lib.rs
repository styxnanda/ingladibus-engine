//! Content pack loading and validation (docs/08 §1). Packs are untrusted input: sizes are
//! bounded and every problem is reported as a [`ContentError`], never a panic.

// Tests may unwrap: a panic there is the failure signal.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

mod db;
mod defs2;
mod error;
mod load;
mod mvp2;
mod raw;

pub use db::{
    ContentDb, CourtshipDef, Expression, FertilityDef, GeneDef, GeneInit, GeneticsDef, LocationDef,
    MortalityDef, NameTable, PackInfo, Residence, SetupDef, StageDef, TraitDef,
};
pub use defs2::{
    ActionDef, Behavior, ChoiceDef, Consideration, Curve, DirectorDef, EconomyDef, EventTrigger,
    GoalDef, GoalMethod, Metric, ModifierDef, NeedDef, RoleDef, Scope, StagnationCheck,
    StoryletDef, Trigger,
};
pub use error::{ContentError, ContentErrors};
pub use load::{MAX_FILE_BYTES, load_pack, load_pack_from_sources};

#[cfg(test)]
mod tests;
