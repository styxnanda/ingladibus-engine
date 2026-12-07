//! The simulation's data: persons, households, scheduled events and the snapshot.

use std::collections::BTreeSet;

use ie_protocol::{CauseRef, DeathCause, Sex};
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
    /// The one scheduled conception check that is still valid.
    pub conception_due: Option<SimTime>,
    /// Household.
    pub household: HouseholdId,
    /// Where the person lives.
    pub location: LocationId,
    /// Money held.
    pub money: Money,
    /// Need pressures, one per pack need. Lazy: see [`Person::need_base`].
    pub needs: Vec<NeedSlot>,
    /// What the person is doing, if anything.
    pub activity: Option<Activity>,
    /// When the next decision is due (older scheduled decisions are stale).
    pub decide_due: Option<SimTime>,
    /// The best health this person can reach (lower for hereditary conditions), permille.
    pub max_health: u16,
    /// Condition tags: `(symbol, expiry tick; 0 means permanent)`.
    pub tags: Vec<(u32, u64)>,
    /// Occupation (index into the pack's roles).
    pub occupation: Option<u16>,
    /// Skill at the occupation (permille).
    pub skill: u16,
    /// Standing among others (permille, -1000..=1000).
    pub reputation: i16,
    /// Remembered episodes, at most [`MEMORY_CAP`].
    pub memories: Vec<Memory>,
    /// Pursued goals (indices into the pack's goals), at most [`GOAL_CAP`].
    pub goals: Vec<u16>,
    /// How this person sees others, sorted by id, at most [`REL_CAP`].
    pub rels: Vec<Rel>,
    /// A suggestion from the player, used at the next decision.
    pub nudge: Option<(u16, Option<PersonId>)>,
    /// What recently shaped this person's life, newest first, at most [`CAUSE_CAP`].
    pub causes: Vec<CauseRef>,
    /// Storylets that fired for this person lately: `(def, time)`; used for cooldowns.
    pub fired: Vec<(u16, SimTime)>,
}

/// Most memories a person keeps.
pub const MEMORY_CAP: usize = 32;
/// Most goals a person pursues at once.
pub const GOAL_CAP: usize = 3;
/// Most relationships a person tracks.
pub const REL_CAP: usize = 48;
/// Most recent causes a person remembers.
pub const CAUSE_CAP: usize = 4;

/// A lazily evaluated need: pressure is `clamp(base + rate * days since at)`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct NeedSlot {
    /// Pressure when last set (0..=1000).
    pub base: u16,
    /// When it was set.
    pub at: SimTime,
}

/// What a person is doing right now.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Activity {
    /// Action (index into the pack's actions).
    pub action: u16,
    /// Who it is aimed at.
    pub target: Option<PersonId>,
    /// When it began.
    pub started: SimTime,
    /// When it finishes.
    pub ends: SimTime,
}

/// One remembered episode.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Memory {
    /// Kind (symbol id).
    pub kind: u32,
    /// About whom.
    pub other: Option<PersonId>,
    /// Good (+) or bad (-), permille.
    pub valence: i16,
    /// How vivid, permille.
    pub salience: u16,
    /// When it happened.
    pub when: SimTime,
}

/// A directed relationship: how its owner sees `other`.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Rel {
    /// The other person.
    pub other: PersonId,
    /// Liking, -1000..=1000.
    pub affinity: i16,
    /// Trust, 0..=1000.
    pub trust: u16,
    /// Familiarity, 0..=1000.
    pub fam: u16,
}

/// State of one settlement.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Place {
    /// Food in store.
    pub food: i64,
    /// Price of one unit of food.
    pub price: i64,
    /// Prosperity, 1000 is normal.
    pub prosperity: u16,
    /// Active modifiers: `(symbol, expiry tick)`.
    pub mods: Vec<(u32, u64)>,
}

/// A storylet choice waiting for the player.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Pending {
    /// Instance number.
    pub instance: u64,
    /// Storylet.
    pub def: u16,
    /// Who chooses.
    pub a: PersonId,
    /// The other party.
    pub b: Option<PersonId>,
    /// Where.
    pub place: LocationId,
}

/// The drama manager's memory.
#[derive(Clone, Eq, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct DirectorState {
    /// Current tension, 0..=100.
    pub tension: i32,
    /// Population at each year end, newest last (at most 11).
    pub pop_history: Vec<u32>,
    /// Times of notable events in the last five years.
    pub notable: Vec<u64>,
    /// Director picks lately: `(storylet, time)`.
    pub picked: Vec<(u16, u64)>,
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
    /// What led to the death, most direct first.
    pub causes: Vec<CauseRef>,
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
    /// A person finishes an action and decides the next one.
    Decide(PersonId),
    /// A partnered woman may conceive.
    Conception(PersonId),
    /// A pregnancy comes to term.
    Birth(PersonId),
    /// A calendar year ends: yearly counters reset.
    YearEnd,
    /// A month ends: food, health, wages, careers.
    Monthly,
    /// A periodic storylet's timer (index into the pack's storylets).
    StoryletTick(u16),
    /// The director looks at the world.
    DirectorTick,
    /// A scheduled storylet starts.
    Spawn {
        /// Storylet.
        def: u16,
        /// First party.
        a: Option<PersonId>,
        /// Second party.
        b: Option<PersonId>,
    },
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
    /// Storylets that have fired.
    pub total_storylets: u64,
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
    /// Settlements, indexed by `LocationId`.
    pub places: Vec<Place>,
    /// The drama manager.
    pub director: DirectorState,
    /// Next storylet instance number.
    pub next_instance: u64,
    /// Storylet choices waiting for the player.
    pub pending: Vec<Pending>,
    /// The person the player controls.
    pub possessed: Option<PersonId>,
    /// Settlement storylet cooldowns: `(def, place, time)`.
    pub place_fired: Vec<(u16, u16, u64)>,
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
