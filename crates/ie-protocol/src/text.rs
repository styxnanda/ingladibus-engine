//! Display text. The engine is language-free; clients resolve ids with this bundle.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Everything a client needs to turn ids into words. Built by the CLI from the loaded pack.
#[derive(Clone, Eq, PartialEq, Default, Debug, Serialize, Deserialize)]
pub struct TextBundle {
    /// Name of the world.
    pub world_name: String,
    /// Days in a year of the world's calendar, so clients can date events from tick offsets.
    pub days_per_year: u32,
    /// Names indexed by `NameId`.
    pub names: Vec<String>,
    /// Life stage names indexed by `StageId`.
    pub stages: Vec<String>,
    /// Trait names, in the order of `PersonCardView::traits`.
    pub traits: Vec<String>,
    /// Gene names, in the order of `PersonCardView::genes`.
    pub genes: Vec<String>,
    /// Location names indexed by `LocationId`.
    pub locations: Vec<String>,
    /// All other text by key (months, seasons, causes of death...).
    pub text: BTreeMap<String, String>,
}

impl TextBundle {
    /// Name for a `NameId`, or `?` if out of range.
    #[must_use]
    pub fn name(&self, id: ie_types::NameId) -> &str {
        usize::try_from(id.0)
            .ok()
            .and_then(|i| self.names.get(i))
            .map_or("?", String::as_str)
    }

    /// Text for a key, or the key itself if missing.
    #[must_use]
    pub fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.text.get(key).map_or(key, String::as_str)
    }
}
