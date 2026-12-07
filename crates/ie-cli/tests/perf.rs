//! Performance gate (docs/14 M2.7): one simulated year with 10,000 living people in under 5 s.
//! Wall-clock time is measured here in the test, never inside the simulation. Run with
//! `cargo test --release -p ie-cli --test perf -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ie_sim::{Simulation, Unlimited};

#[test]
#[ignore = "slow; run in release"]
fn ten_thousand_people_one_year_under_five_seconds() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
    let mut db = ie_content::load_pack(&dir).unwrap();
    db.setup.founder_count = 10_000;
    db.setup.households = 2_500;
    db.fertility.carrying_capacity = 10_000;
    let content = Arc::new(db);
    let tpy = content.calendar.ticks_per_year();
    let mut sim = Simulation::new(Arc::clone(&content), 7).unwrap();
    let living = sim.living().count();
    assert!(living >= 10_000, "only {living} living");
    let start = sim.now();
    // One warm-up year, then three measured years.
    sim.advance(start.saturating_add(tpy), &mut Unlimited);
    sim.drain_events();
    let mut worst = 0.0f64;
    for y in 2..=4u64 {
        let t = Instant::now();
        sim.advance(start.saturating_add(y * tpy), &mut Unlimited);
        let secs = t.elapsed().as_secs_f64();
        sim.drain_events();
        eprintln!("year {y}: {secs:.2} s with {} living", sim.living().count());
        worst = worst.max(secs);
    }
    assert!(worst < 5.0, "slowest year took {worst:.2} s");
}
