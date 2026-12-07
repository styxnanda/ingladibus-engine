//! MVP2 behaviour: explainable deaths and partnerships, possession and choices, nudges.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ie_protocol::{Command, EventKind, View, ViewRequest};
use ie_sim::{Simulation, Unlimited};

fn napoleon() -> Arc<ie_content::ContentDb> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
    Arc::new(ie_content::load_pack(&dir).unwrap_or_else(|e| panic!("{e}")))
}

#[test]
fn every_death_and_partnership_has_a_cause_chain() {
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year();
    for seed in 1..=3u64 {
        let mut sim = Simulation::new(Arc::clone(&content), seed).unwrap();
        let start = sim.now();
        let (mut deaths, mut pairs) = (0, 0);
        for y in 1..=60u64 {
            sim.advance(start.saturating_add(y * tpy), &mut Unlimited);
            for e in sim.drain_events() {
                match e.kind {
                    EventKind::Died { .. } => {
                        deaths += 1;
                        assert!(!e.causes.is_empty(), "death without causes: {e:?}");
                    }
                    EventKind::Partnered { .. } => {
                        pairs += 1;
                        assert!(!e.causes.is_empty(), "partnership without causes: {e:?}");
                    }
                    _ => {}
                }
            }
        }
        assert!(
            deaths > 20 && pairs > 20,
            "seed {seed}: {deaths} deaths, {pairs} pairs"
        );
    }
}

#[test]
fn a_possessed_person_is_asked_and_the_answer_is_applied() {
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year();
    let mut asked = false;
    'seeds: for seed in 1..=8u64 {
        let mut sim = Simulation::new(Arc::clone(&content), seed).unwrap();
        let start = sim.now();
        // The oldest founders are the most likely to be pulled into duels and feuds.
        let ids: Vec<_> = sim.living().take(60).map(|p| p.id).collect();
        for id in ids {
            let mut sim2 = Simulation::new(Arc::clone(&content), seed).unwrap();
            sim2.apply(&Command::Possess(Some(id)));
            for m in 1..=(40 * 12u64) {
                sim2.advance(start.saturating_add(m * tpy / 12), &mut Unlimited);
                if sim2.awaiting_choice() {
                    let View::Choices(list) = sim2.build_view(&ViewRequest::Choices) else {
                        panic!("wrong view")
                    };
                    assert!(!list.is_empty());
                    sim2.apply(&Command::ChooseStoryletOption {
                        instance: list[0].instance,
                        choice: 0,
                    });
                    assert!(
                        sim2.build_view(&ViewRequest::Choices).eq(&View::Choices(
                            list.iter().skip(1).cloned().collect::<Vec<_>>()
                        )),
                        "the answered prompt is still pending"
                    );
                    assert!(sim2.check_invariants().is_empty());
                    asked = true;
                    break 'seeds;
                }
                if sim2.person(id).is_none() {
                    break;
                }
            }
        }
        let _ = &mut sim;
    }
    assert!(asked, "no possessed person was ever offered a choice");
}

#[test]
fn a_nudge_changes_what_a_person_does() {
    let content = napoleon();
    let rest = content
        .actions
        .iter()
        .position(|a| a.id.ends_with("rest"))
        .unwrap();
    let mut sim = Simulation::new(Arc::clone(&content), 1).unwrap();
    let id = sim
        .living()
        .find(|p| p.decide_due.is_some())
        .map(|p| p.id)
        .unwrap();
    sim.apply(&Command::Nudge {
        person: id,
        action: u16::try_from(rest).unwrap(),
        target: None,
    });
    sim.apply(&Command::Watch(id));
    let t0 = sim.now();
    for h in 1..=(10 * 24u64) {
        sim.advance(t0.saturating_add(h * ie_types::HOUR), &mut Unlimited);
        if let View::Explain(Some(e)) = sim.build_view(&ViewRequest::Explain(id))
            && !e.recomputed
            && e.time > t0
        {
            let chosen = e.chosen.and_then(|i| e.options.get(i)).unwrap();
            assert_eq!(
                usize::from(chosen.action),
                rest,
                "the nudge was not followed"
            );
            return;
        }
    }
    panic!("the nudged person never decided");
}

#[test]
fn invariants_hold_over_a_long_run() {
    let content = napoleon();
    let tpy = content.calendar.ticks_per_year();
    let mut sim = Simulation::new(Arc::clone(&content), 5).unwrap();
    let start = sim.now();
    for y in 1..=80u64 {
        sim.advance(start.saturating_add(y * tpy), &mut Unlimited);
        sim.drain_events();
        let v = sim.check_invariants();
        assert!(v.is_empty(), "year {y}: {:?}", &v[..v.len().min(5)]);
    }
}
