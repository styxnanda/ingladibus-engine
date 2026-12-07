//! A save committed to the repository must load on every OS and match both its own hash and a
//! world rebuilt from the seed. CI runs this on Windows, Linux and macOS (docs/12 §5).
//! Set `IE_UPDATE_GOLDEN=1` to regenerate the fixture after an intentional change.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use ie_persist::{read_header, read_snapshot, write_snapshot};
use ie_sim::{Simulation, Unlimited};

const YEARS: u64 = 60;
const SEED: u64 = 1;

fn content() -> Arc<ie_content::ContentDb> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs/napoleon");
    Arc::new(ie_content::load_pack(&dir).unwrap())
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/napoleon_seed1_y60.iesave")
}

fn rebuilt() -> Simulation {
    let c = content();
    let mut sim = Simulation::new(Arc::clone(&c), SEED).unwrap();
    let t = sim
        .now()
        .saturating_add(YEARS * c.calendar.ticks_per_year());
    sim.advance(t, &mut Unlimited);
    sim
}

#[test]
fn committed_save_loads_and_matches_a_rebuilt_world() {
    if std::env::var_os("IE_UPDATE_GOLDEN").is_some() {
        write_snapshot(&fixture(), &rebuilt()).unwrap();
    }
    let header = read_header(&fixture()).unwrap();
    let loaded = read_snapshot(&fixture(), content()).unwrap();
    assert_eq!(loaded.state_hash(), header.state_hash);
    assert_eq!(
        rebuilt().state_hash(),
        header.state_hash,
        "simulation output changed; regenerate the fixture if intended"
    );
}
