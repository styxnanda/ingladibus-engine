//! MVP2 acceptance gates that need both the simulation and Tales (docs/14 M2.6, M2.8).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use ie_sim::{Simulation, Unlimited};

fn pack() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon")
}

/// At least three distinct notable stories in each century, in at least 80% of seeds.
#[test]
fn three_notable_stories_per_century_in_most_seeds() {
    let content = Arc::new(ie_content::load_pack(&pack()).unwrap());
    let tpy = content.calendar.ticks_per_year();
    let seeds = 10u64;
    let mut good = 0;
    for seed in 1..=seeds {
        let mut sim = Simulation::new(Arc::clone(&content), seed).unwrap();
        let start = sim.now();
        let mut events = Vec::new();
        for y in 1..=300u64 {
            sim.advance(start.saturating_add(y * tpy), &mut Unlimited);
            events.extend(sim.drain_events());
        }
        let arcs = ie_tales::detect_arcs(&events, tpy);
        let first = events.first().map_or(1, |e| e.time.0 / tpy + 1);
        let mut ok = true;
        for c in 0..3u64 {
            let (a, b) = (first + c * 100, first + c * 100 + 99);
            let mut picked = ie_tales::pick_arcs(&arcs, a, a + 49, 6);
            picked.extend(ie_tales::pick_arcs(&arcs, a + 50, b, 6));
            let mut kinds: Vec<_> = picked.iter().map(|x| x.events.clone()).collect();
            kinds.sort();
            kinds.dedup();
            eprintln!("seed {seed} century {c}: {} stories", kinds.len());
            if kinds.len() < 3 {
                ok = false;
            }
        }
        if ok {
            good += 1;
        }
    }
    assert!(
        good * 5 >= seeds * 4,
        "only {good}/{seeds} seeds had 3 stories per century"
    );
}

fn ie(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_ie"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "ie {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn tales_is_reproducible_and_every_line_is_sourced() {
    let dir = std::env::temp_dir().join(format!("ie-tales-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let d = dir.to_string_lossy().to_string();
    let p = pack().to_string_lossy().to_string();
    ie(&[
        "headless",
        "--pack",
        &p,
        "--seed",
        "4",
        "--years",
        "120",
        "--save-dir",
        &d,
    ]);
    for lang in ["en", "id"] {
        let a = ie(&[
            "--lang", lang, "tales", "--world", "--pack", &p, "--save", &d,
        ]);
        let b = ie(&[
            "--lang", lang, "tales", "--world", "--pack", &p, "--save", &d,
        ]);
        assert_eq!(a, b, "{lang}: report differs between runs");
        assert!(
            !a.contains("text.tales"),
            "{lang}: a text key is missing\n{a}"
        );
        let bad = ie_tales::unsourced_lines(&a);
        assert!(
            bad.is_empty(),
            "{lang}: lines without source events: {bad:?}"
        );
        assert!(a.matches("<!-- ev:").count() > 20);
    }
    // The same events always give the same bytes, whichever language is chosen first.
    let _ = std::fs::remove_dir_all(&dir);
}
