//! Raw TOML shapes (docs/08 §1). Unknown fields are rejected so typos are caught.

use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawPack {
    pub id: String,
    #[allow(dead_code)]
    pub name: Option<String>,
    pub version: String,
    pub engine: Option<String>,
    #[serde(default)]
    pub depends: Vec<String>,
    #[serde(default)]
    pub load_order: i32,
    pub seed_setup: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawCalendar {
    pub months: Vec<u16>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum AiField {
    Flag(#[allow(dead_code)] bool),
    Level(#[allow(dead_code)] String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawStage {
    pub id: String,
    pub from_age: String,
    pub label: Option<String>,
    #[allow(dead_code)]
    pub ai: Option<AiField>,
    pub can_court: Option<bool>,
    pub can_work: Option<bool>,
    pub coming_of_age: Option<bool>,
    #[allow(dead_code)]
    pub work_efficiency: Option<f64>,
    #[serde(rename = "override")]
    pub override_: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawInfantExtra {
    pub until: String,
    pub rate: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawMortality {
    pub gompertz_a: f64,
    pub gompertz_b: f64,
    pub makeham_c: f64,
    pub infant_extra: RawInfantExtra,
    pub max_age: String,
    pub low_health_mult: f64,
    pub frailty_mult: f64,
    pub childbirth_risk: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawFertility {
    pub curve: Vec<(String, f64)>,
    pub check_interval: String,
    pub pregnancy_duration: String,
    pub twins_chance: f64,
    pub postpartum: String,
    pub ideal_family_size: u32,
    pub over_ideal_factor: f64,
    pub carrying_capacity: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawCourtship {
    pub interval: String,
    pub preferred_age_diff: i32,
    pub age_penalty_per_year: u32,
    pub weight_age: u32,
    pub weight_traits: u32,
    pub min_attraction: u32,
    pub success: f64,
    pub top_k: u8,
    pub taboo_kinship: f64,
    pub kinship_depth: u8,
    pub remarry_delay: String,
    pub residence: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct RawLifecycle {
    #[serde(default)]
    pub stage: Vec<RawStage>,
    pub mortality: Option<RawMortality>,
    pub fertility: Option<RawFertility>,
    pub courtship: Option<RawCourtship>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawGenetics {
    pub trait_noise_sd: f64,
    pub inbreeding_frailty_scale: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawInit {
    pub dist: String,
    pub mean: Option<f64>,
    pub sd: Option<f64>,
    pub p: Option<f64>,
    pub high: Option<u16>,
    pub low: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawMutation {
    pub rate: f64,
    pub sd: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawGene {
    pub id: String,
    pub label: Option<String>,
    #[allow(dead_code)]
    pub alleles: Option<String>,
    pub init: RawInit,
    pub expression: String,
    pub threshold: Option<u16>,
    pub mutation: RawMutation,
    #[serde(rename = "override")]
    pub override_: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawTraitMapping {
    #[serde(rename = "trait")]
    pub trait_id: String,
    pub label: Option<String>,
    pub genes: Vec<(String, f64)>,
    pub heritability: f64,
    #[serde(rename = "override")]
    pub override_: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct RawGenes {
    pub genetics: Option<RawGenetics>,
    #[serde(default)]
    pub gene: Vec<RawGene>,
    #[serde(default)]
    pub trait_mapping: Vec<RawTraitMapping>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct RawNames {
    #[serde(default)]
    pub given_male: Vec<String>,
    #[serde(default)]
    pub given_female: Vec<String>,
    #[serde(default)]
    pub family: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawLocation {
    pub id: String,
    pub label: Option<String>,
    #[serde(rename = "override")]
    pub override_: Option<bool>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct RawLocations {
    #[serde(default)]
    pub location: Vec<RawLocation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawFounders {
    pub count: u32,
    pub min_age: String,
    pub max_age: String,
    pub households: u32,
    pub money: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawSetup {
    pub name: String,
    pub start_year: u32,
    pub founders: RawFounders,
}

/// A language file: flat `"text.key" = "value"` pairs.
pub type RawText = BTreeMap<String, String>;
