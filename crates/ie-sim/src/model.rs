//! The simulation's data: persons, households, scheduled events and the snapshot.

use std::collections::BTreeSet;

use ie_protocol::{DeathCause, Sex};
use ie_types::{HouseholdId, LocationId, Money, NameId, PersonId, SimTime, StageId};
use serde::{Deserialize, Serialize};

use crate::scheduler::QueueState;

/// A living person.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Person {
    /// Stable id.
    pub id: PersonId,
    /// Given name.
    pub given: NameId,
    /// Family name.
    pub family: NameId,
    /// Sex.
    pub sex: Sex,
    /// Birth time.
    pub born: SimTime,
    /// Founders are 0; children are one more than their parents' maximum.
    pub generation: u32,
    /// Mother, if known.
    pub mother: Option<PersonId>,
    /// Father, if known.
    pub father: Option<PersonId>,
    /// Children born to this person (alive or dead), in birth order.
    pub children: Vec<PersonId>,
    /// One allele pair per gene, in the pack's gene order.
    pub genome: Vec<(u16, u16)>,
    /// Expressed traits, in the pack's trait order.
    pub traits: Vec<u16>,
    /// Health (permille). Low for people with a hereditary condition.
    pub health: u16,
    /// Inbreeding burden (permille).
    pub frailty: u16,
    /// When this person will die of natural causes.
    pub death_at: SimTime,
    /// Current life stage.
    pub stage: StageId,
    /// Partner, if any.
    pub partner: Option<PersonId>,
    /// When the current partnership began.
    pub partner_since: SimTime,
    /// When a pregnancy ends.
    pub pregnant_until: Option<SimTime>,
    /// Father of the current pregnancy.
    pub pregnancy_father: Option<PersonId>,
    /// The one scheduled courtship attempt that is still valid (older ones are stale).
    pub courtship_due: Option<SimTime>,
    /// The one scheduled conception check that is still valid.
    pub conception_due: Option<SimTime>,
    /// Household.
    pub household: HouseholdId,
    /// Where the person lives.
    pub location: LocationId,
    /// Money held.
    pub money: Money,
}

/// The compact record kept for someone who has died.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct HistoricalPerson {
    /// Stable id.
    pub id: PersonId,
    /// Given name.
    pub given: NameId,
    /// Family name.
    pub family: NameId,
    /// Sex.
    pub sex: Sex,
    /// Birth time.
    pub born: SimTime,
    /// Death time.
    pub died: SimTime,
    /// Cause of death.
    pub cause: DeathCause,
    /// Generation.
    pub generation: u32,
    /// Mother, if known.
    pub mother: Option<PersonId>,
    /// Father, if known.
    pub father: Option<PersonId>,
    /// Children (alive or dead).
    pub children: Vec<PersonId>,
    /// Partner at death (or the last partner).
    pub partner: Option<PersonId>,
    /// Genome, kept so descendants can still be traced.
    pub genome: Vec<(u16, u16)>,
    /// Expressed traits.
    pub traits: Vec<u16>,
    /// Health at death.
    pub health: u16,
    /// Frailty.
    pub frailty: u16,
    /// Stage at death.
    pub stage: StageId,
    /// Where they lived.
    pub location: LocationId,
}

/// A group of people living together.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Household {
    /// Members, sorted by id.
    pub members: BTreeSet<PersonId>,
    /// The household's home.
    pub home: LocationId,
}

/// What the scheduler dispatches (docs/03 §2, MVP1 subset).
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum SimEvent {
    /// A person turns another year older.
    Birthday(PersonId),
    /// A person's sampled death time arrives.
    HealthCheck(PersonId),
    /// A person looks for a partner.
    Courtship(PersonId),
    /// A partnered woman may conceive.
    Conception(PersonId),
    /// A pregnancy comes to term.
    Birth(PersonId),
    /// A calendar year ends: yearly counters reset.
    YearEnd,
}

/// Running counters.
#[derive(Copy, Clone, Eq, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct Stats {
    /// Births since the year began.
    pub births_year: u32,
    /// Deaths since the year began.
    pub deaths_year: u32,
    /// Everyone ever born, founders included.
    pub total_born: u64,
    /// Everyone who has died.
    pub total_died: u64,
}

/// A complete, serializable copy of the world (docs/10 §2). Produced by `Simulation::snapshot`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldSnapshot {
    /// Hash of the content the world was built with.
    pub content_hash: [u8; 32],
    /// Root seed.
    pub seed: u64,
    /// Current time.
    pub now: SimTime,
    /// Pending scheduled events.
    pub queue: QueueState<SimEvent>,
    /// Living persons, sorted by id.
    pub persons: Vec<Person>,
    /// Dead persons, sorted by id.
    pub dead: Vec<HistoricalPerson>,
    /// Households, sorted by id.
    pub households: Vec<(HouseholdId, Household)>,
    /// Next person id to hand out.
    pub next_person: u64,
    /// Next household id to hand out.
    pub next_household: u32,
    /// Next event id to hand out.
    pub next_event: u64,
    /// Counters.
    pub stats: Stats,
}

/// Why a simulation could not be built or restored.
#[derive(Clone, Eq, PartialEq, Debug)]
pub enum SimError {
    /// A snapshot was made with different content.
    ContentMismatch,
    /// A snapshot is internally inconsistent.
    BadSnapshot(String),
}

impl std::fmt::Display for SimError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SimError::ContentMismatch => {
                f.write_str("the snapshot was made with different content packs")
            }
            SimError::BadSnapshot(why) => write!(f, "invalid snapshot: {why}"),
        }
    }
}

impl std::error::Error for SimError {}
