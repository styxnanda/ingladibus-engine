//! The compiled, immutable content database (docs/08 §1 step 7).
//!
//! Time quantities are ticks. Rates and probabilities are `f64`: they are read-only
//! parameters, never persisted state, and are consumed through `libm` and `+ - * /` only.

use std::collections::BTreeMap;

use ie_expr::Symbols;
use ie_types::{Calendar, LocationId, NameId, StageId};

/// A pack that took part in the load.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct PackInfo {
    /// Pack id.
    pub id: String,
    /// Pack version.
    pub version: String,
}

/// A life stage.
#[derive(Clone, PartialEq, Debug)]
pub struct StageDef {
    /// Namespaced id, e.g. `base:adult`.
    pub id: String,
    /// Text key for the display name.
    pub label: String,
    /// Age at which the stage starts, in ticks.
    pub from_age: u64,
    /// May court and partner.
    pub can_court: bool,
    /// May work (used from MVP2).
    pub can_work: bool,
    /// Entering this stage is "coming of age".
    pub coming_of_age: bool,
}

/// Gompertz-Makeham mortality (docs/05 §2).
#[derive(Clone, PartialEq, Debug)]
pub struct MortalityDef {
    /// Baseline hazard at age 0 (per year).
    pub a: f64,
    /// Aging rate (per year).
    pub b: f64,
    /// Age-independent background hazard (per year).
    pub c: f64,
    /// Extra infant hazard applies below this age (ticks).
    pub infant_until: u64,
    /// Extra infant hazard (per year).
    pub infant_rate: f64,
    /// Nobody lives past this age (ticks).
    pub max_age: u64,
    /// Hazard multiplier when health is low.
    pub low_health_mult: f64,
    /// Extra hazard per unit of frailty (1.0 frailty adds this much).
    pub frailty_mult: f64,
    /// Chance a mother dies in childbirth.
    pub childbirth_risk: f64,
}

/// Fertility, pregnancy and population pressure (docs/05 §4).
#[derive(Clone, PartialEq, Debug)]
pub struct FertilityDef {
    /// Per-check conception probability by the mother's age: `(age ticks, probability)`.
    pub curve: Vec<(u64, f64)>,
    /// Time between conception checks.
    pub check_interval: u64,
    /// Length of a pregnancy.
    pub pregnancy: u64,
    /// Chance a birth is twins.
    pub twins_chance: f64,
    /// Time after a birth before the next conception check.
    pub postpartum: u64,
    /// Population at which conception reaches zero (MVP1 stand-in for resource limits).
    pub carrying_capacity: u32,
}

/// Where a new couple lives.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Residence {
    /// The woman moves to the man's household.
    Patrilocal,
    /// The man moves to the woman's household.
    Matrilocal,
}

/// Courtship and partnership rules (docs/05 §3).
#[derive(Clone, PartialEq, Debug)]
pub struct CourtshipDef {
    /// Attraction (0..=1000) a person needs to feel before a court action can succeed.
    pub min_attraction: u32,
    /// Base chance per attempt that a chosen pair partners.
    pub success: f64,
    /// Kinship coefficient at or above which partnering is forbidden.
    pub taboo_kinship: f64,
    /// Generations considered when computing kinship.
    pub kinship_depth: u8,
    /// Delay before a widowed person courts again.
    pub remarry_delay: u64,
    /// Where a new couple lives.
    pub residence: Residence,
}

/// How a gene's two alleles combine into an expressed value.
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum Expression {
    /// Mean of the alleles.
    Additive,
    /// Higher allele.
    DominantHigh,
    /// Lower allele.
    DominantLow,
    /// 1000 if both alleles reach the threshold, else 0.
    RecessiveThreshold,
}

/// How founders' alleles are drawn.
#[derive(Copy, Clone, PartialEq, Debug)]
pub enum GeneInit {
    /// Normal distribution, clamped to 0..=1000.
    Normal {
        /// Mean.
        mean: f64,
        /// Standard deviation.
        sd: f64,
    },
    /// `high` with probability `p`, otherwise `low`.
    Bernoulli {
        /// Probability of `high`.
        p: f64,
        /// Value when drawn.
        high: u16,
        /// Value otherwise.
        low: u16,
    },
}

/// A gene.
#[derive(Clone, PartialEq, Debug)]
pub struct GeneDef {
    /// Namespaced id.
    pub id: String,
    /// Text key for the display name.
    pub label: String,
    /// Founder distribution.
    pub init: GeneInit,
    /// Expression rule.
    pub expression: Expression,
    /// Threshold for `RecessiveThreshold`.
    pub threshold: u16,
    /// Chance an inherited allele mutates.
    pub mutation_rate: f64,
    /// Standard deviation of a mutation.
    pub mutation_sd: f64,
}

/// A trait expressed from genes plus upbringing (docs/04 §1).
#[derive(Clone, PartialEq, Debug)]
pub struct TraitDef {
    /// Namespaced id.
    pub id: String,
    /// Text key for the display name.
    pub label: String,
    /// Contributing genes: `(index into ContentDb::genes, weight)`.
    pub genes: Vec<(usize, f64)>,
    /// Share of the trait that is genetic.
    pub heritability: f64,
}

/// Genetics-wide parameters.
#[derive(Copy, Clone, PartialEq, Debug)]
pub struct GeneticsDef {
    /// Standard deviation of the non-genetic noise in a trait.
    pub trait_noise_sd: f64,
    /// Frailty (permille) per unit of parents' kinship coefficient.
    pub inbreeding_frailty_scale: f64,
}

/// All names, with the lists they belong to.
#[derive(Clone, Eq, PartialEq, Default, Debug)]
pub struct NameTable {
    /// Every distinct name, indexed by `NameId`.
    pub all: Vec<String>,
    /// Male given names.
    pub given_male: Vec<NameId>,
    /// Female given names.
    pub given_female: Vec<NameId>,
    /// Family names.
    pub family: Vec<NameId>,
}

/// A place.
#[derive(Clone, Eq, PartialEq, Debug)]
pub struct LocationDef {
    /// Namespaced id.
    pub id: String,
    /// Text key for the display name.
    pub label: String,
}

/// Initial world setup.
#[derive(Clone, PartialEq, Debug)]
pub struct SetupDef {
    /// Text key for the world's name.
    pub name_key: String,
    /// Calendar year at which the simulation starts (founders were born earlier).
    pub start_year: u32,
    /// Number of founders.
    pub founder_count: u32,
    /// Youngest founder (ticks).
    pub founder_min_age: u64,
    /// Oldest founder (ticks).
    pub founder_max_age: u64,
    /// Number of founding households.
    pub households: u32,
    /// Money each founder starts with.
    pub money: i64,
}

/// Everything a simulation needs from content. Immutable once built.
#[derive(Clone, PartialEq, Debug)]
pub struct ContentDb {
    /// Packs loaded, in load order.
    pub packs: Vec<PackInfo>,
    /// BLAKE3 over the normalized pack files; stored in saves.
    pub content_hash: [u8; 32],
    /// The calendar.
    pub calendar: Calendar,
    /// Life stages, ordered by starting age. `StageId` indexes this.
    pub stages: Vec<StageDef>,
    /// Mortality.
    pub mortality: MortalityDef,
    /// Fertility.
    pub fertility: FertilityDef,
    /// Courtship.
    pub courtship: CourtshipDef,
    /// Genetics-wide parameters.
    pub genetics: GeneticsDef,
    /// Genes, sorted by id. The genome has one allele pair per gene, in this order.
    pub genes: Vec<GeneDef>,
    /// Traits, sorted by id.
    pub traits: Vec<TraitDef>,
    /// Names.
    pub names: NameTable,
    /// Locations, sorted by id. `LocationId` indexes this.
    pub locations: Vec<LocationDef>,
    /// Initial setup.
    pub setup: SetupDef,
    /// Display text by key, English (the fallback language).
    pub text: BTreeMap<String, String>,
    /// Display text per language code (`en`, `id`...).
    pub texts: BTreeMap<String, BTreeMap<String, String>>,
    /// Needs.
    pub needs: Vec<crate::defs2::NeedDef>,
    /// Actions.
    pub actions: Vec<crate::defs2::ActionDef>,
    /// Roles.
    pub roles: Vec<crate::defs2::RoleDef>,
    /// Goals.
    pub goals: Vec<crate::defs2::GoalDef>,
    /// Storylets.
    pub storylets: Vec<crate::defs2::StoryletDef>,
    /// Director settings.
    pub director: crate::defs2::DirectorDef,
    /// Economy settings.
    pub economy: crate::defs2::EconomyDef,
    /// How attracted `self` is to `target`, 0..=1 (docs/05 §4).
    pub attraction: ie_expr::Program,
    /// How much `self` (a woman) wants another child now, 0..=1.
    pub fertility_desire: ie_expr::Program,
    /// Interned words used by expressions and tags.
    pub symbols: Symbols,
    /// Pack-defined causes of death, from `kill('...')` effects.
    pub causes: Vec<String>,
}

impl ContentDb {
    /// The stage a person of `age` ticks is in.
    #[must_use]
    pub fn stage_for_age(&self, age: u64) -> StageId {
        let mut idx = 0usize;
        for (i, s) in self.stages.iter().enumerate() {
            if age >= s.from_age {
                idx = i;
            }
        }
        StageId(u8::try_from(idx).unwrap_or(u8::MAX))
    }

    /// Definition of a stage.
    #[must_use]
    pub fn stage(&self, id: StageId) -> Option<&StageDef> {
        self.stages.get(usize::from(id.0))
    }

    /// Definition of a location.
    #[must_use]
    pub fn location(&self, id: LocationId) -> Option<&LocationDef> {
        self.locations.get(usize::from(id.0))
    }

    /// Display text for a key.
    #[must_use]
    pub fn text(&self, key: &str) -> Option<&str> {
        self.text.get(key).map(String::as_str)
    }

    /// Age in ticks at which people come of age.
    #[must_use]
    pub fn coming_of_age_age(&self) -> u64 {
        self.stages
            .iter()
            .find(|s| s.coming_of_age)
            .map_or(0, |s| s.from_age)
    }
}
