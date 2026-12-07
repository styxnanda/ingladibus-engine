use std::collections::BTreeMap;
use std::path::PathBuf;

use proptest::prelude::*;

use crate::{ContentDb, load_pack, load_pack_from_sources};

fn packs_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packs")
}

fn napoleon() -> ContentDb {
    load_pack(&packs_dir().join("napoleon"))
        .unwrap_or_else(|e| panic!("napoleon failed to load:\n{e}"))
}

#[test]
fn napoleon_and_base_load() {
    let db = napoleon();
    assert_eq!(
        db.packs.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["base", "napoleon"]
    );
    assert_eq!(db.calendar.days_per_year(), 365);
    assert_eq!(db.stages.len(), 5);
    assert_eq!(db.stages[3].id, "base:adult");
    assert!(db.stages[3].coming_of_age && db.stages[3].can_court);
    assert!(db.genes.len() >= 4 && db.traits.len() >= 4);
    assert_eq!(db.locations.len(), 8);
    assert_eq!(db.setup.founder_count, 160);
    assert_eq!(db.setup.households, 40);
    assert_eq!(
        db.text("text.world.name"),
        Some("Europe under Napoleon, 1805")
    );
    // Genes are sorted by id, traits resolve to gene indices.
    assert!(db.genes.windows(2).all(|w| w[0].id < w[1].id));
    assert!(
        db.traits
            .iter()
            .all(|t| t.genes.iter().all(|(i, _)| *i < db.genes.len()))
    );
}

#[test]
fn loading_is_deterministic_and_hash_is_stable() {
    let (a, b) = (napoleon(), napoleon());
    assert_eq!(a.content_hash, b.content_hash);
    assert_eq!(a, b);
}

#[test]
fn stage_lookup_by_age() {
    let db = napoleon();
    let year = db.calendar.ticks_per_year();
    assert_eq!(db.stage_for_age(0).0, 0);
    assert_eq!(db.stage_for_age(3 * year - 1).0, 0);
    assert_eq!(db.stage_for_age(3 * year).0, 1);
    assert_eq!(db.stage_for_age(16 * year).0, 3);
    assert_eq!(db.stage_for_age(90 * year).0, 4);
    assert_eq!(db.coming_of_age_age(), 16 * year);
}

fn sources_from_repo() -> BTreeMap<String, BTreeMap<String, String>> {
    let mut all = BTreeMap::new();
    for pack in ["base", "napoleon"] {
        let dir = packs_dir().join(pack);
        let mut files = BTreeMap::new();
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Ok(t) = std::fs::read_to_string(&path) {
                    let rel = path
                        .strip_prefix(&dir)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    files.insert(rel, t);
                }
            }
        }
        all.insert(pack.to_owned(), files);
    }
    all
}

#[test]
fn in_memory_load_matches_directory_load_and_ignores_line_endings() {
    let from_dir = napoleon();
    let mut sources = sources_from_repo();
    let from_mem = load_pack_from_sources("napoleon", sources.clone()).unwrap();
    assert_eq!(from_dir.content_hash, from_mem.content_hash);
    // CRLF and a BOM must not change the content hash (docs/16 §3).
    for files in sources.values_mut() {
        for text in files.values_mut() {
            *text = format!("\u{feff}{}", text.replace('\n', "\r\n"));
        }
    }
    let crlf = load_pack_from_sources("napoleon", sources).unwrap();
    assert_eq!(from_dir.content_hash, crlf.content_hash);
}

fn errors_of(mutate: impl FnOnce(&mut BTreeMap<String, BTreeMap<String, String>>)) -> String {
    let mut sources = sources_from_repo();
    mutate(&mut sources);
    match load_pack_from_sources("napoleon", sources) {
        Ok(_) => String::from("<loaded without errors>"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn reports_syntax_errors_with_position() {
    let msg = errors_of(|s| {
        s.get_mut("napoleon").unwrap().insert(
            "genes.toml".into(),
            "[genetics]\ntrait_noise_sd = \n".into(),
        );
    });
    assert!(msg.contains("napoleon:genes.toml:2:"), "{msg}");
}

#[test]
fn collects_all_errors_not_just_the_first() {
    let msg = errors_of(|s| {
        let h = s.get_mut("napoleon").unwrap();
        h.insert(
            "locations.toml".into(),
            "[[location]]\nid = \"BAD ID\"\n".into(),
        );
        h.insert("names/names.toml".into(), "given_male = []\n".into());
    });
    assert!(msg.contains("invalid id"), "{msg}");
    assert!(msg.contains("at least one male given name"), "{msg}");
}

#[test]
fn rejects_duplicates_and_unknown_overrides() {
    let msg = errors_of(|s| {
        let h = s.get_mut("napoleon").unwrap();
        h.insert("locations.toml".into(), "[[location]]\nid = \"a\"\n[[location]]\nid = \"a\"\n[[location]]\nid = \"b\"\noverride = true\n".into());
    });
    assert!(msg.contains("duplicate id \"napoleon:a\""), "{msg}");
    assert!(msg.contains("which no earlier pack defines"), "{msg}");
}

#[test]
fn override_replaces_a_base_stage() {
    let mut sources = sources_from_repo();
    sources.get_mut("napoleon").unwrap().insert(
        "lifecycle.toml".into(),
        "[[stage]]\nid = \"base:elder\"\nfrom_age = \"55y\"\ncan_court = true\ncan_work = true\noverride = true\n".into(),
    );
    let db = load_pack_from_sources("napoleon", sources).unwrap();
    let elder = db.stages.iter().find(|s| s.id == "base:elder").unwrap();
    assert_eq!(elder.from_age, 55 * db.calendar.ticks_per_year());
}

#[test]
fn semantic_validation() {
    let msg = errors_of(|s| {
        s.get_mut("napoleon").unwrap().insert("setup.toml".into(), "name = \"text.world.name\"\nstart_year = 5\n[founders]\ncount = 1\nmin_age = \"50y\"\nmax_age = \"40y\"\nhouseholds = 3\nmoney = 0\n".into());
    });
    assert!(msg.contains("founders.count"), "{msg}");
    assert!(msg.contains("min_age is above"), "{msg}");
    assert!(msg.contains("start_year must exceed"), "{msg}");
    let msg = errors_of(|s| {
        s.get_mut("base").unwrap().insert(
            "lifecycle.toml".into(),
            "[[stage]]\nid = \"a\"\nfrom_age = \"1y\"\n".into(),
        );
    });
    assert!(msg.contains("must start at age 0"), "{msg}");
    assert!(msg.contains("coming_of_age"), "{msg}");
    let msg = errors_of(|s| {
        s.get_mut("napoleon").unwrap().insert("genes.toml".into(), "[genetics]\ntrait_noise_sd = 1\ninbreeding_frailty_scale = 1\n[[trait_mapping]]\ntrait = \"t\"\ngenes = [[\"nope\", 1.0]]\nheritability = 2.0\n".into());
    });
    assert!(msg.contains("unknown gene"), "{msg}");
    assert!(
        msg.contains("heritability must be between 0 and 1"),
        "{msg}"
    );
    let msg = errors_of(|s| {
        s.get_mut("napoleon").unwrap().insert(
            "text/en.toml".into(),
            "\"text.world.name\" = \"x\"\n".into(),
        );
    });
    assert!(msg.contains("missing text key"), "{msg}");
}

#[test]
fn dependency_problems() {
    let mut sources = sources_from_repo();
    sources.remove("base");
    let msg = load_pack_from_sources("napoleon", sources)
        .unwrap_err()
        .to_string();
    assert!(msg.contains("base"), "{msg}");
    let msg = errors_of(|s| {
        s.get_mut("napoleon").unwrap().insert("pack.toml".into(), "id = \"napoleon\"\nversion = \"1\"\nengine = \">=9.0.0\"\ndepends = [\"base\"]\nseed_setup = \"setup.toml\"\n".into());
    });
    assert!(msg.contains("needs engine"), "{msg}");
    let msg = errors_of(|s| {
        s.get_mut("base").unwrap().insert(
            "pack.toml".into(),
            "id = \"base\"\nversion = \"1\"\ndepends = [\"napoleon\"]\n".into(),
        );
    });
    assert!(msg.contains("cycle"), "{msg}");
}

#[test]
fn oversized_files_are_rejected() {
    let msg = errors_of(|s| {
        s.get_mut("napoleon")
            .unwrap()
            .insert("names/names.toml".into(), "x".repeat(5 * 1024 * 1024));
    });
    assert!(msg.contains("too large"), "{msg}");
}

proptest! {
    /// Arbitrary text in any pack file must produce errors or a database, never a panic.
    #[test]
    fn garbage_never_panics(file in prop::sample::select(vec!["calendar.toml", "lifecycle.toml", "genes.toml", "locations.toml", "setup.toml", "text/en.toml", "names/names.toml", "pack.toml"]),
                            junk in ".{0,300}") {
        let mut sources = sources_from_repo();
        sources.get_mut("napoleon").unwrap().insert(file.to_owned(), junk);
        let _ = load_pack_from_sources("napoleon", sources);
    }

    /// Mutating bytes of a valid file must never panic.
    #[test]
    fn mutated_valid_files_never_panic(file in prop::sample::select(vec!["lifecycle.toml", "genes.toml", "setup.toml"]),
                                       pos in 0usize..2000, byte in any::<u8>()) {
        let mut sources = sources_from_repo();
        let pack = if file == "lifecycle.toml" { "base" } else { "napoleon" };
        let text = sources.get_mut(pack).unwrap().get_mut(file).unwrap();
        let mut bytes = text.clone().into_bytes();
        if !bytes.is_empty() {
            let i = pos % bytes.len();
            bytes[i] = byte;
        }
        *text = String::from_utf8_lossy(&bytes).into_owned();
        let _ = load_pack_from_sources("napoleon", sources);
    }
}
