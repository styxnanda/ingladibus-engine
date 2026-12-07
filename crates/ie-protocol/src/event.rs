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
    /// Worn down by hunger.
    Starvation,
    /// Killed by something a pack defined (index into `TextBundle::causes`).
    Custom(u16),
}

/// Something that helped bring an event about (docs/04 §5 cause chains). Ids index the lists in
/// `TextBundle`.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum CauseRef {
    /// Plain old age.
    Aging,
    /// Bad luck: the background risk of any day.
    Misfortune,
    /// A storylet fired (index into `TextBundle::storylets`).
    Storylet(u16),
    /// A need had become critical (index into `TextBundle::needs`).
    Need(u16),
    /// An action was being performed (index into `TextBundle::actions`).
    Action(u16),
    /// A life goal was being pursued (index into `TextBundle::goals`).
    Goal(u16),
    /// A condition tag (index into `TextBundle::symbols`).
    Tag(u32),
    /// Strong liking between the two people.
    Affinity,
    /// Another event (by id).
    Event(EventId),
    /// The director nudged the world (index into `TextBundle::storylets`).
    Director(u16),
    /// A player command.
    Player,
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
    /// A storylet fired.
    Storylet {
        /// Storylet (index into `TextBundle::storylets`).
        def: u16,
        /// Instance number.
        instance: u64,
        /// Where it happened.
        place: LocationId,
    },
    /// Someone moved to another place.
    Moved {
        /// Who.
        person: PersonId,
        /// From.
        from: LocationId,
        /// To.
        to: LocationId,
    },
    /// Someone took up or lost an occupation.
    RoleChanged {
        /// Who.
        person: PersonId,
        /// New role (index into `TextBundle::roles`).
        role: Option<u16>,
    },
    /// A relationship crossed a threshold.
    RelationshipChanged {
        /// Whose view changed.
        a: PersonId,
        /// Of whom.
        b: PersonId,
        /// New affinity, -1000..=1000.
        affinity: i16,
    },
    /// The director injected a storylet.
    DirectorIntervened {
        /// Why (index into `TextBundle::text` key `text.director.<n>`).
        reason: u8,
        /// The storylet it chose.
        storylet: u16,
    },
    /// A command was refused.
    CommandRejected {
        /// Short reason key.
        reason: u8,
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
    /// What led to it (at most a few).
    pub causes: Vec<CauseRef>,
}
