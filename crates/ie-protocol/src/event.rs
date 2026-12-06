//! Domain events: engine to clients, logs and chronicle (docs/09 §2).

use ie_types::{LocationId, Money, NameId, PersonId, SimTime};
use serde::{Deserialize, Serialize};

/// Biological sex.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum Sex {
    /// Female.
    Female,
    /// Male.
    Male,
}

/// Why someone died. Display text is resolved by clients.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum DeathCause {
    /// Old age: the Gompertz term dominated.
    Aging,
    /// The age-independent background risk.
    Background,
    /// The extra risk in early childhood.
    Infancy,
    /// Died giving birth.
    Childbirth,
}

/// Monotonic event identifier, stable across replays.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct EventId(pub u64);

/// How a person took part in an event.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum ParticipantRole {
    /// Did the thing.
    Actor,
    /// Had it done to them.
    Target,
    /// Saw it.
    Witness,
    /// Gained from it.
    Beneficiary,
    /// Was harmed by it.
    Victim,
}

/// A person in an event, with their name ids so logs can render without a lookup.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct Participant {
    /// Who.
    pub person: PersonId,
    /// Their role.
    pub role: ParticipantRole,
    /// Given name.
    pub given: NameId,
    /// Family name.
    pub family: NameId,
}

/// What happened (MVP1 subset).
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum EventKind {
    /// A child was born.
    Born {
        /// The child.
        child: PersonId,
        /// The mother.
        mother: Option<PersonId>,
        /// The father.
        father: Option<PersonId>,
        /// Where.
        at: LocationId,
    },
    /// A person died.
    Died {
        /// Who died.
        person: PersonId,
        /// Why.
        cause: DeathCause,
        /// Age in whole years.
        age_years: u16,
    },
    /// A person reached adulthood.
    ComingOfAge {
        /// Who.
        person: PersonId,
    },
    /// Two people became partners.
    Partnered {
        /// First partner (the one who initiated).
        a: PersonId,
        /// Second partner.
        b: PersonId,
    },
    /// An inheritance changed hands.
    Inherited {
        /// The deceased.
        from: PersonId,
        /// The heir.
        to: PersonId,
        /// Amount.
        money: Money,
    },
}

/// One thing that happened, with a stable id and time.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct DomainEvent {
    /// Monotonic id.
    pub id: EventId,
    /// When it happened.
    pub time: SimTime,
    /// 0..=100; higher is more notable.
    pub importance: u8,
    /// What happened.
    pub kind: EventKind,
    /// Who was involved.
    pub participants: Vec<Participant>,
}
