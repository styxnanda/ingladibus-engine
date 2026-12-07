//! Definitions added in MVP2: needs, actions, roles, goals, storylets, director, economy.

use ie_expr::Program;

/// A need. Pressure runs 0..=1000; higher is worse (docs/04 §2).
#[derive(Clone, PartialEq, Debug)]
pub struct NeedDef {
    /// Namespaced id.
    pub id: String,
    /// Text key.
    pub label: String,
    /// Pressure at birth.
    pub start: u16,
    /// Pressure gained per day (may be negative).
    pub rate: i32,
    /// Pressure at which a person is woken to decide.
    pub urgent: u16,
    /// Pressure at which the person suffers.
    pub critical: u16,
    /// Health lost per day, in permille, while critical.
    pub damage: i32,
}

/// A utility response curve, evaluated on an input in 0..=1.
#[derive(Clone, PartialEq, Debug)]
pub enum Curve {
    /// `slope * x + offset`.
    Linear {
        /// Slope.
        slope: f64,
        /// Offset.
        offset: f64,
    },
    /// `slope * x^exp + offset`.
    Quadratic {
        /// Exponent (a small integer).
        exp: u32,
        /// Slope.
        slope: f64,
        /// Offset.
        offset: f64,
    },
    /// `1 / (1 + e^(-k (x - mid)))`.
    Logistic {
        /// Steepness.
        k: f64,
        /// Midpoint.
        mid: f64,
    },
    /// `hi` at or above `at`, else `lo`.
    Step {
        /// Threshold.
        at: f64,
        /// Value below.
        lo: f64,
        /// Value at or above.
        hi: f64,
    },
    /// Linear interpolation between points sorted by x.
    Piecewise(Vec<(f64, f64)>),
}

/// One utility input: a DSL expression through a curve.
#[derive(Clone, PartialEq, Debug)]
pub struct Consideration {
    /// Label for explanations.
    pub label: String,
    /// Input expression, 0..=1.
    pub input: Program,
    /// Response curve.
    pub curve: Curve,
    /// Weight (1.0 is plain).
    pub weight: f64,
}

/// Engine behaviour attached to an action.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Behavior {
    /// Only needs and effects.
    None,
    /// Earn the role's wage, build skill.
    Work,
    /// Court the target; may end in a partnership.
    Court,
    /// Spend time with the target; builds affinity.
    Socialize,
    /// Move to another place.
    Travel,
    /// Look after dependent children.
    Care,
}

/// What a person can do.
#[derive(Clone, PartialEq, Debug)]
pub struct ActionDef {
    /// Namespaced id.
    pub id: String,
    /// Text key.
    pub label: String,
    /// How long it takes, in ticks.
    pub duration: u64,
    /// Condition to be available.
    pub requires: Option<Program>,
    /// Engine behaviour.
    pub behavior: Behavior,
    /// Aimed at another person.
    pub targeted: bool,
    /// Utility inputs.
    pub considerations: Vec<Consideration>,
    /// Need pressure change on completion: (need index, delta).
    pub need_effects: Vec<(usize, i32)>,
    /// Effects on completion.
    pub effects: Vec<Program>,
    /// Tags (symbol ids).
    pub tags: Vec<u32>,
    /// Base weight.
    pub weight: f64,
    /// May be cut short when a need becomes urgent.
    pub interruptible: bool,
}

/// An occupation.
#[derive(Clone, PartialEq, Debug)]
pub struct RoleDef {
    /// Namespaced id.
    pub id: String,
    /// Text key.
    pub label: String,
    /// Money earned per day worked, before prosperity.
    pub wage: i64,
    /// Minimum age in ticks.
    pub min_age: u64,
    /// Jobs per place; 0 means unlimited.
    pub slots: u32,
    /// Children of holders get priority.
    pub hereditary: bool,
    /// How well a person suits the role, 0..=1 (used when choosing a career).
    pub fit: Program,
}

/// One way of pursuing a goal.
#[derive(Clone, PartialEq, Debug)]
pub struct GoalMethod {
    /// Condition for this method.
    pub when: Program,
    /// Actions that get a bonus while it applies (action indices).
    pub actions: Vec<usize>,
}

/// A life goal (docs/04 §6).
#[derive(Clone, PartialEq, Debug)]
pub struct GoalDef {
    /// Namespaced id.
    pub id: String,
    /// Text key.
    pub label: String,
    /// Minimum age in ticks.
    pub min_age: u64,
    /// How attractive it is to a person, 0..=1.
    pub desirability: Program,
    /// Whether it has been achieved.
    pub satisfied: Program,
    /// Methods, first applicable wins.
    pub methods: Vec<GoalMethod>,
}

/// What a storylet is about.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Scope {
    /// Once per period for the world.
    World,
    /// Once per period for each settlement.
    Settlement,
    /// Once per period for each household.
    Household,
    /// Once per period for each person.
    Person,
    /// Two people, from an event or a spawn.
    Pair,
}

/// What starts a storylet.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Trigger {
    /// On a timer.
    Periodic,
    /// When a domain event happens.
    OnEvent,
    /// Only the director starts it.
    Director,
    /// Only `spawn_storylet` starts it.
    Scheduled,
}

/// Events a storylet can listen for.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum EventTrigger {
    /// A child was born (a = child, b = mother).
    Born,
    /// Someone died (a = the dead, b = partner).
    Died,
    /// Someone came of age.
    ComingOfAge,
    /// Two people paired (a, b).
    Partnered,
    /// A relationship crossed a threshold (a, b).
    RelationshipChanged,
}

/// An option inside a storylet.
#[derive(Clone, PartialEq, Debug)]
pub struct ChoiceDef {
    /// Local id.
    pub id: String,
    /// Text key shown to a player.
    pub label: String,
    /// Utility for the deciding person, 0..=1.
    pub utility: Program,
    /// Effects if chosen.
    pub effects: Vec<Program>,
}

/// A content-defined event (docs/08 §4).
#[derive(Clone, PartialEq, Debug)]
pub struct StoryletDef {
    /// Namespaced id.
    pub id: String,
    /// Scope.
    pub scope: Scope,
    /// Trigger.
    pub trigger: Trigger,
    /// Period in ticks for periodic storylets.
    pub period: u64,
    /// Months (1-based) in which a periodic storylet may fire; empty means any.
    pub months: Vec<u16>,
    /// Event listened for.
    pub on: Option<EventTrigger>,
    /// Condition.
    pub requires: Option<Program>,
    /// Chance or weight, 0..=1 for periodic; relative weight for director picks.
    pub weight: Option<Program>,
    /// Minimum time between firings for the same subject.
    pub cooldown: u64,
    /// Contribution to director tension, -100..=100.
    pub tension: i32,
    /// Effects (`a` and `b` are the roles).
    pub effects: Vec<Program>,
    /// Chronicle importance (0 = not recorded) and text key.
    pub chronicle: Option<(u8, String)>,
    /// Choices; empty means no choice.
    pub choices: Vec<ChoiceDef>,
    /// Tags (symbol ids), `director` marks director storylets.
    pub tags: Vec<u32>,
    /// A possessed person's choice pauses the game.
    pub pause_for_player: bool,
}

/// Metrics the director can check.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Metric {
    /// Population change over 10 years, as a ratio.
    PopulationGrowth10y,
    /// Inequality of money, 0..=1.
    GiniWealth,
    /// Notable events in the last 5 years.
    NotableEvents5y,
}

/// A stagnation check.
#[derive(Clone, PartialEq, Debug)]
pub struct StagnationCheck {
    /// What to measure.
    pub metric: Metric,
    /// Fires if the metric is below this.
    pub below: Option<f64>,
    /// Fires if the metric is above this.
    pub above: Option<f64>,
    /// Tags (symbol ids) of storylets to prefer.
    pub inject_tags: Vec<u32>,
}

/// The drama manager's settings (docs/08 §5).
#[derive(Clone, PartialEq, Debug)]
pub struct DirectorDef {
    /// How often it acts, in ticks.
    pub tick: u64,
    /// Base target tension, 0..=100.
    pub base: f64,
    /// Length of one tension wave, in ticks.
    pub wave_period: u64,
    /// Height of the wave.
    pub wave_amplitude: f64,
    /// Tension lost per tick.
    pub decay: f64,
    /// Checks.
    pub checks: Vec<StagnationCheck>,
}

/// Food and prices (docs/07 §4), deliberately simple.
#[derive(Clone, PartialEq, Debug)]
pub struct EconomyDef {
    /// Food each person eats per month.
    pub ration: i64,
    /// Price of one unit at balance.
    pub base_price: i64,
    /// How fast prices follow scarcity.
    pub price_k: f64,
    /// Lowest price.
    pub price_min: i64,
    /// Highest price.
    pub price_max: i64,
    /// Food grown per inhabitant per year at prosperity 1.
    pub harvest_per_capita: i64,
    /// Share of the yearly harvest arriving in each month; sums to about 1.
    pub harvest_curve: Vec<f64>,
    /// Stock kept per inhabitant before spoilage, as a multiple of a monthly ration.
    pub stock_cap_months: i64,
    /// What place modifiers do to the economy.
    pub modifiers: Vec<ModifierDef>,
}

/// The economic effect of a place modifier such as `drought`.
#[derive(Clone, PartialEq, Debug)]
pub struct ModifierDef {
    /// Modifier word (symbol id).
    pub sym: u32,
    /// Multiplier on the harvest while active.
    pub harvest: f64,
    /// Prosperity change per month while active, in permille.
    pub prosperity: i32,
}
