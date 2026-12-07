//! Views: what a client asks to see and what it gets back (docs/09 §3).

use ie_types::{CalDate, LocationId, Money, Permille, PersonId, SimTime, StageId};
use serde::{Deserialize, Serialize};

use crate::command::Speed;
use crate::event::{CauseRef, DeathCause, DomainEvent, Sex};

/// How to order the people list.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum PeopleSort {
    /// By id (birth order).
    Id,
    /// Oldest first.
    Age,
}

/// What a client wants to look at. Also used as the key of the answer.
#[derive(Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub enum ViewRequest {
    /// Population counters and this year's births and deaths.
    Summary,
    /// A list of people, living first; dead people are included when `include_dead` is set.
    People {
        /// Order.
        sort: PeopleSort,
        /// Include dead people.
        include_dead: bool,
        /// Maximum rows.
        limit: u16,
    },
    /// One person in detail.
    PersonCard(PersonId),
    /// Why a person does what they do: the last decision, or what they would do now.
    Explain(PersonId),
    /// Settlements: population, food, prices.
    Places,
    /// Storylet choices waiting for the possessed person.
    Choices,
    /// Everything recorded about a person, from the event log.
    Legend(PersonId),
    /// Ancestors and descendants of a person.
    FamilyTree {
        /// The person in the middle.
        root: PersonId,
        /// Generations up.
        up: u8,
        /// Generations down.
        down: u8,
    },
}

/// A short description of one person.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PersonRow {
    /// Id.
    pub id: PersonId,
    /// Given name id.
    pub given: ie_types::NameId,
    /// Family name id.
    pub family: ie_types::NameId,
    /// Sex.
    pub sex: Sex,
    /// Age in whole years (at death for the dead).
    pub age_years: u16,
    /// Life stage (the stage at death for the dead).
    pub stage: StageId,
    /// Still alive.
    pub alive: bool,
    /// Current partner (last partner for the dead).
    pub partner: Option<PersonId>,
    /// Generation number (founders are 0).
    pub generation: u32,
}

/// Population counters.
#[derive(Clone, Eq, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct SummaryView {
    /// Living people.
    pub population: u32,
    /// Living children (below coming of age).
    pub children: u32,
    /// Living people who are partnered.
    pub partnered: u32,
    /// Pregnant women.
    pub pregnant: u32,
    /// Households.
    pub households: u32,
    /// Births since the year began.
    pub births_this_year: u32,
    /// Deaths since the year began.
    pub deaths_this_year: u32,
    /// Everyone ever born, founders included.
    pub total_born: u64,
    /// Everyone who has died.
    pub total_died: u64,
    /// Highest generation alive.
    pub max_generation: u32,
    /// Director tension, 0..=1000.
    pub tension: u16,
    /// The person being played, if any.
    pub possessed: Option<PersonId>,
    /// A choice is waiting for the player.
    pub awaiting_choice: bool,
}

/// What a person is doing.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ActivityView {
    /// Action (index into `TextBundle::actions`).
    pub action: u16,
    /// Who it is aimed at.
    pub target: Option<PersonRow>,
    /// When it finishes.
    pub ends: SimTime,
}

/// One remembered episode.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct MemoryView {
    /// Kind (symbol id).
    pub kind: u32,
    /// About whom.
    pub other: Option<PersonId>,
    /// Felt good (+) or bad (-), -1000..=1000.
    pub valence: i16,
    /// When.
    pub when: SimTime,
}

/// How a person sees someone else.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct RelView {
    /// The other person.
    pub other: PersonRow,
    /// Liking, -1000..=1000.
    pub affinity: i16,
    /// Trust, 0..=1000.
    pub trust: u16,
}

/// One person in detail.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PersonCardView {
    /// The basics.
    pub row: PersonRow,
    /// Birth time.
    pub born: SimTime,
    /// Death time and cause, if dead.
    pub died: Option<(SimTime, DeathCause)>,
    /// Mother.
    pub mother: Option<PersonRow>,
    /// Father.
    pub father: Option<PersonRow>,
    /// Partner.
    pub partner: Option<PersonRow>,
    /// Children, oldest first.
    pub children: Vec<PersonRow>,
    /// Expressed traits, in `TextBundle::traits` order.
    pub traits: Vec<Permille>,
    /// Allele pairs, in `TextBundle::genes` order.
    pub genes: Vec<(u16, u16)>,
    /// Health.
    pub health: Permille,
    /// Frailty (inbreeding burden).
    pub frailty: Permille,
    /// Money held.
    pub money: Money,
    /// Where they live.
    pub location: LocationId,
    /// People in their household (0 for the dead).
    pub household_size: u32,
    /// Pregnant, and when the birth is due.
    pub pregnant_until: Option<SimTime>,
    /// Role (index into `TextBundle::roles`).
    pub occupation: Option<u16>,
    /// Skill, 0..=1000.
    pub skill: Permille,
    /// Reputation, -1000..=1000.
    pub reputation: i16,
    /// Needs: (index into `TextBundle::needs`, pressure).
    pub needs: Vec<(u16, Permille)>,
    /// Active goals (index into `TextBundle::goals`).
    pub goals: Vec<u16>,
    /// Current action.
    pub activity: Option<ActivityView>,
    /// Active tags (symbol ids).
    pub tags: Vec<u32>,
    /// Memories, newest first.
    pub memories: Vec<MemoryView>,
    /// Strongest relationships.
    pub relations: Vec<RelView>,
    /// What recently shaped their life.
    pub causes: Vec<CauseRef>,
}

/// One scored option of a decision.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct OptionTrace {
    /// Action (index into `TextBundle::actions`).
    pub action: u16,
    /// Target person.
    pub target: Option<PersonId>,
    /// Final score, 0..=1000.
    pub score: u32,
    /// Considerations: label, raw input and curve output, both 0..=1000.
    pub factors: Vec<(String, i32, i32)>,
    /// Bonus from a goal, momentum or a nudge, 0..=1000 (multiplier x1000 minus 1000).
    pub bonus: i32,
}

/// Why a person did (or would do) something.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ExplainView {
    /// Who.
    pub person: PersonRow,
    /// When the decision was made (or now, if recomputed).
    pub time: SimTime,
    /// Recomputed from the present state rather than recorded.
    pub recomputed: bool,
    /// Best options first.
    pub options: Vec<OptionTrace>,
    /// Which option was taken.
    pub chosen: Option<usize>,
    /// The random draw used to pick among the leaders, 0..=1000.
    pub roll: u32,
}

/// One settlement.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct PlaceView {
    /// Location.
    pub id: LocationId,
    /// Living inhabitants.
    pub population: u32,
    /// Food stock.
    pub food: i64,
    /// Price of food.
    pub food_price: i64,
    /// Prosperity, 1000 is normal.
    pub prosperity: u16,
    /// Active modifiers (symbol ids).
    pub modifiers: Vec<u32>,
}

/// A choice for the possessed person.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ChoicePrompt {
    /// Instance to answer with `ChooseStoryletOption`.
    pub instance: u64,
    /// Storylet (index into `TextBundle::storylets`).
    pub storylet: u16,
    /// The person choosing.
    pub who: PersonId,
    /// The other person involved.
    pub other: Option<PersonId>,
    /// Text keys of the options, in order.
    pub options: Vec<String>,
}

/// A descendant and their partner.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct TreeNode {
    /// The person.
    pub person: PersonRow,
    /// Their partner, if any.
    pub partner: Option<PersonRow>,
    /// Their children.
    pub children: Vec<TreeNode>,
}

/// An ancestor with their own known parents.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct AncestorNode {
    /// The person.
    pub person: PersonRow,
    /// Their mother, if known and within range.
    pub mother: Option<Box<AncestorNode>>,
    /// Their father, if known and within range.
    pub father: Option<Box<AncestorNode>>,
}

/// Ancestors and descendants of one person.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct TreeView {
    /// The root and `up` generations of ancestors.
    pub ancestors: AncestorNode,
    /// The root and `down` generations of descendants.
    pub descendants: TreeNode,
}

/// The answer to a [`ViewRequest`].
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub enum View {
    /// Answer to `Summary`.
    Summary(SummaryView),
    /// Answer to `People`.
    People(Vec<PersonRow>),
    /// Answer to `PersonCard`; `None` if the person is unknown.
    PersonCard(Option<Box<PersonCardView>>),
    /// Answer to `Explain`.
    Explain(Option<Box<ExplainView>>),
    /// Answer to `Places`.
    Places(Vec<PlaceView>),
    /// Answer to `Choices`.
    Choices(Vec<ChoicePrompt>),
    /// Answer to `Legend`.
    Legend(Vec<DomainEvent>),
    /// Answer to `FamilyTree`; `None` if the person is unknown.
    FamilyTree(Option<Box<TreeView>>),
}

/// Key of a view inside a [`ViewSet`].
pub type ViewKey = ViewRequest;

/// Clock state, built by the host.
#[derive(Copy, Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ClockView {
    /// Current simulation time.
    pub time: SimTime,
    /// Current date.
    pub date: CalDate,
    /// Selected speed.
    pub speed: Speed,
    /// Whether time is stopped.
    pub paused: bool,
    /// Achieved speed in simulated days per wall-clock second.
    pub effective_days_per_second: u64,
}

/// Everything a client sees, published atomically after each advance.
#[derive(Clone, Eq, PartialEq, Debug, Serialize, Deserialize)]
pub struct ViewSet {
    /// Bumped on every publish.
    pub version: u64,
    /// Clock state.
    pub clock: ClockView,
    /// Answers to the current subscriptions.
    pub views: Vec<(ViewKey, View)>,
}

impl ViewSet {
    /// Find the answer to a request.
    #[must_use]
    pub fn get(&self, key: &ViewKey) -> Option<&View> {
        self.views.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}
