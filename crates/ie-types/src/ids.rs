//! Stable entity identifiers (docs/03 §3).

use serde::{Deserialize, Serialize};

/// Stable, monotonic identifier of a person. Never reused.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct PersonId(pub u64);

/// Index of a name in the pack's name table. Text is resolved by clients.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct NameId(pub u32);

/// Index of a location in the pack's location table (sorted by content ID).
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct LocationId(pub u16);

/// Index of a life stage in the pack's stage table (ordered by starting age).
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct StageId(pub u8);

/// Stable, monotonic identifier of a household. Never reused.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct HouseholdId(pub u32);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_by_inner_value() {
        assert!(PersonId(1) < PersonId(2));
        assert_eq!(PersonId(7), PersonId(7));
    }

    #[test]
    fn serializes_as_plain_number() {
        assert_eq!(serde_json::to_string(&PersonId(42)).unwrap(), "42");
        assert_eq!(
            serde_json::from_str::<PersonId>("42").unwrap(),
            PersonId(42)
        );
    }
}
