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
    /// Words (tags, ids) indexed by symbol id.
    pub symbols: Vec<String>,
    /// Need names indexed by need id.
    pub needs: Vec<String>,
    /// Action names indexed by action id.
    pub actions: Vec<String>,
    /// Goal names indexed by goal id.
    pub goals: Vec<String>,
    /// Role names indexed by role id.
    pub roles: Vec<String>,
    /// Storylet names indexed by storylet id.
    pub storylets: Vec<String>,
    /// Pack-defined causes of death, indexed by `DeathCause::Custom`.
    pub causes: Vec<String>,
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

    /// Name from one of the id-indexed lists, or `?`.
    #[must_use]
    pub fn item(list: &[String], id: usize) -> &str {
        list.get(id).map_or("?", String::as_str)
    }

    /// Resolve a chronicle template. `{a}`, `{b}` and `{place}` become names, and
    /// `{pick: x | y | z}` chooses one alternative deterministically from `seed`.
    #[must_use]
    pub fn render(template: &str, a: &str, b: &str, place: &str, seed: u64) -> String {
        let mut out = String::new();
        let mut rest = template;
        let mut n = 0u64;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let Some(close) = rest[open..].find('}') else {
                out.push_str(&rest[open..]);
                return out;
            };
            let inner = &rest[open + 1..open + close];
            match inner {
                "a" => out.push_str(a),
                "b" => out.push_str(b),
                "place" => out.push_str(place),
                _ => {
                    if let Some(alts) = inner.strip_prefix("pick:") {
                        let list: Vec<&str> = alts.split('|').map(str::trim).collect();
                        let h = seed
                            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            .wrapping_add(n.wrapping_mul(0xBF58_476D_1CE4_E5B9));
                        let i = usize::try_from((h >> 33) % list.len().max(1) as u64).unwrap_or(0);
                        out.push_str(list.get(i).copied().unwrap_or(""));
                        n += 1;
                    } else {
                        out.push_str(&rest[open..=open + close]);
                    }
                }
            }
            rest = &rest[open + close + 1..];
        }
        out.push_str(rest);
        out
    }

    /// Text for a key, or the key itself if missing.
    #[must_use]
    pub fn text<'a>(&'a self, key: &'a str) -> &'a str {
        self.text.get(key).map_or(key, String::as_str)
    }
}
