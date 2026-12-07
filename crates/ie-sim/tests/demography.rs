//! Demography bands over many seeds (docs/05 §7). Run in release for speed.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ie_sim::{Simulation, Unlimited};

fn napoleon() -> Arc<ie_content::ContentDb> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
    Arc::new(ie_content::load_pack(&dir).unwrap_or_else(|e| panic!("{e}")))
}

/// Population per decade for one seed, checking invariants every year.
fn run(seed: u64, years: u32, check: bool) -> Vec<u32> {
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year();
    let mut sim = Simulation::new(Arc::clone(&content), seed).unwrap();
    let start = sim.now();
    let mut pops = Vec::new();
    for y in 1..=years {
        sim.advance(start.saturating_add(u64::from(y) * tpy), &mut Unlimited);
        if check {
            let v = sim.check_invariants();
            assert!(
                v.is_empty(),
                "seed {seed} year {y}: {:?}",
                &v[..v.len().min(5)]
            );
        }
        if y % 10 == 0 {
            pops.push(u32::try_from(sim.living().count()).unwrap());
        }
    }
    pops
}

#[test]
fn single_seed_prints_trajectory() {
    let pops = run(1, 300, true);
    eprintln!("seed 1 population per decade: {pops:?}");
    assert!(pops.last().copied().unwrap_or(0) > 0);
}

struct Metrics {
    e0: f64,
    e16: f64,
    kids: f64,
    pop: usize,
    founders: usize,
    gens: u32,
}

fn measure(seed: u64) -> Metrics {
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year() as f64;
    let end = content
        .calendar
        .year_start(content.setup.start_year)
        .saturating_add(300 * content.calendar.ticks_per_year());
    let mut sim = Simulation::new(Arc::clone(&content), seed).unwrap();
    sim.advance(end, &mut Unlimited);
    let (mut s0, mut n0, mut s16, mut n16) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut kids, mut moms) = (0.0f64, 0.0f64);
    for h in sim.dead() {
        let age = h.died.saturating_since(h.born) as f64 / tpy;
        if h.generation > 0 {
            s0 += age;
            n0 += 1.0;
        }
        if h.generation > 0 && age >= 16.0 {
            s16 += age - 16.0;
            n16 += 1.0;
        }
        if h.sex == ie_protocol::Sex::Female && h.partner.is_some() && age >= 45.0 {
            kids += h.children.len() as f64;
            moms += 1.0;
        }
    }
    let gens = sim.living().map(|p| p.generation).max().unwrap_or(0);
    Metrics {
        e0: s0 / n0.max(1.0),
        e16: s16 / n16.max(1.0),
        kids: kids / moms.max(1.0),
        pop: sim.living().count(),
        founders: content.setup.founder_count as usize,
        gens,
    }
}

#[test]
fn bands_over_20_seeds() {
    let mut ok = 0;
    for seed in 1..=20 {
        let m = measure(seed);
        let pass = (30.0..=45.0).contains(&m.e0)
            && (30.0..=45.0).contains(&m.e16)
            && (3.0..=6.0).contains(&m.kids)
            && (m.founders * 3 / 10..=m.founders * 20).contains(&m.pop)
            && m.gens >= 10;
        eprintln!(
            "seed {seed}: e0 {:.1} e16 {:.1} kids {:.2} pop {} gens {} {}",
            m.e0,
            m.e16,
            m.kids,
            m.pop,
            m.gens,
            if pass { "ok" } else { "FAIL" }
        );
        if pass {
            ok += 1;
        }
    }
    assert!(ok >= 16, "only {ok}/20 seeds inside the bands");
}
