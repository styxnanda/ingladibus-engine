//! Commands: client to engine (docs/09 §1). MVP1 has clock and session commands only.

use ie_types::PersonId;
use serde::{Deserialize, Serialize};

/// A client request. Journaled by the host with `(sim_time, seq)`.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum Command {
    /// Stop advancing time.
    Pause,
    /// Continue advancing time.
    Resume,
    /// Change the clock speed.
    SetSpeed(Speed),
    /// Advance by this many ticks, then pause.
    StepFor(u64),
    /// Write a snapshot now.
    Save,
    /// Keep decision traces for this person.
    Watch(PersonId),
    /// Stop keeping decision traces for this person.
    Unwatch(PersonId),
    /// Play as this person (or stop playing with `None`).
    Possess(Option<PersonId>),
    /// Answer a storylet choice offered to the possessed person.
    ChooseStoryletOption {
        /// Which offered storylet.
        instance: u64,
        /// Index of the choice.
        choice: u8,
    },
    /// Suggest an action to a person: adds a utility bonus at their next decision.
    Nudge {
        /// Who to nudge.
        person: PersonId,
        /// Action index (`TextBundle::actions`).
        action: u16,
        /// Optional target of the action.
        target: Option<PersonId>,
    },
    /// Stop the simulation thread (saving first if a save is configured).
    Quit,
}

/// Clock speed. `X1` is one simulated day per wall-clock second.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum Speed {
    /// 1 simulated day per second.
    X1,
    /// 10 simulated days per second.
    X10,
    /// 100 simulated days per second.
    X100,
    /// 1000 simulated days per second.
    X1000,
    /// As fast as possible.
    Max,
}

impl Speed {
    /// Simulated days per wall-clock second, or `None` for [`Speed::Max`].
    #[must_use]
    pub const fn days_per_second(self) -> Option<u64> {
        match self {
            Speed::X1 => Some(1),
            Speed::X10 => Some(10),
            Speed::X100 => Some(100),
            Speed::X1000 => Some(1000),
            Speed::Max => None,
        }
    }
}
