//! Client/engine contract: commands, events, views (docs/09). Plain serde data only.
//! Depends on `ie-types` and `serde` and nothing else.

mod command;
mod event;
mod text;
mod view;

pub use command::{Command, Speed};
pub use event::{
    CauseRef, DeathCause, DomainEvent, EventId, EventKind, Participant, ParticipantRole, Sex,
};
pub use text::TextBundle;
pub use view::{
    ActivityView, AncestorNode, ChoicePrompt, ClockView, ExplainView, MemoryView, OptionTrace,
    PeopleSort, PersonCardView, PersonRow, PlaceView, RelView, SummaryView, TreeNode, TreeView,
    View, ViewKey, ViewRequest, ViewSet,
};
