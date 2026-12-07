//! Golden determinism (docs/12 §3): same seed -> same state hash, whether run straight,
//! or saved and restored every 7 years. Set `IE_UPDATE_GOLDEN=1` to rewrite the hash files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ie_sim::{Simulation, Unlimited};

fn napoleon() -> Arc<ie_content::ContentDb> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
    Arc::new(ie_content::load_pack(&dir).unwrap_or_else(|e| panic!("{e}")))
}

fn hex(h: [u8; 32]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

/// Hashes at years 10, 25 and 50; `roundtrip` saves and restores through postcard every 7 years.
fn hashes(seed: u64, roundtrip: bool) -> Vec<String> {
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year();
    let mut sim = Simulation::new(Arc::clone(&content), seed).unwrap();
    let start = sim.now();
    let mut out = Vec::new();
    for y in 1..=50u64 {
        sim.advance(start.saturating_add(y * tpy), &mut Unlimited);
        if roundtrip && y % 7 == 0 {
            let bytes = postcard::to_allocvec(&sim.snapshot()).unwrap();
            let snap = postcard::from_bytes(&bytes).unwrap();
            sim = Simulation::restore(Arc::clone(&content), snap).unwrap();
        }
        if matches!(y, 10 | 25 | 50) {
            out.push(hex(sim.state_hash()));
        }
    }
    out
}

fn check_golden(name: &str, seed: u64) {
    let straight = hashes(seed, false);
    assert_eq!(straight, hashes(seed, true), "save/load changed the result");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name);
    let text = straight.join("\n") + "\n";
    if std::env::var_os("IE_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing golden file {name}; run with IE_UPDATE_GOLDEN=1"));
    assert_eq!(
        text,
        expected.replace("\r\n", "\n"),
        "golden hash changed for {name}"
    );
}

#[test]
fn golden_seed_1() {
    check_golden("napoleon_seed1_50y.hash", 1);
}

#[test]
fn golden_seed_2() {
    check_golden("napoleon_seed2_50y.hash", 2);
}

#[test]
fn different_seeds_differ() {
    assert_ne!(hashes(1, false), hashes(2, false));
}

#[test]
fn budgeted_advance_matches_unlimited() {
    struct Every(u32, u32);
    impl ie_sim::Budget for Every {
        fn exhausted(&mut self) -> bool {
            self.1 += 1;
            self.1.is_multiple_of(self.0)
        }
    }
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year();
    let mut a = Simulation::new(Arc::clone(&content), 3).unwrap();
    let mut b = Simulation::new(Arc::clone(&content), 3).unwrap();
    let target = a.now().saturating_add(20 * tpy);
    a.advance(target, &mut Unlimited);
    let mut budget = Every(50, 0);
    while b.advance(target, &mut budget) == ie_sim::AdvanceResult::BudgetExhausted {}
    assert_eq!(a.state_hash(), b.state_hash());
}
