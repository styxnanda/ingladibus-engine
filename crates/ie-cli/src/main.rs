//! The `ie` binary: play, headless, validate, replay, inspect (docs/14 M1.1–M1.6).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use ie_content::ContentDb;
use ie_persist::{SAVE_FILE, WorldStore, read_header};
use ie_protocol::TextBundle;
use ie_sim::{Simulation, Unlimited};
use ie_types::{PersonId, SimTime, paths::ie_paths, sanitize_filename};

#[derive(Parser)]
#[command(name = "ie", version, about = "Ingladibus Engine")]
struct Cli {
    /// Use this directory for saves, config and logs (also: the IE_HOME variable).
    #[arg(long, global = true)]
    home: Option<PathBuf>,
    /// Language of display text and reports (`en`, `id`).
    #[arg(long, global = true, default_value = "en")]
    lang: String,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the simulation in the terminal UI.
    Play {
        /// Pack directory.
        #[arg(long, default_value = "packs/napoleon")]
        pack: PathBuf,
        /// World seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Where the world is saved (default: inside the IE data directory).
        #[arg(long)]
        save_dir: Option<PathBuf>,
        /// Continue the world saved in the save directory instead of starting a new one.
        #[arg(long)]
        load: bool,
    },
    /// Run without a UI and write yearly statistics.
    Headless {
        /// Pack directory.
        #[arg(long, default_value = "packs/napoleon")]
        pack: PathBuf,
        /// World seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Years to simulate.
        #[arg(long, default_value_t = 300)]
        years: u32,
        /// Write a yearly CSV report here.
        #[arg(long)]
        report: Option<PathBuf>,
        /// Check world invariants every year and fail on the first violation.
        #[arg(long)]
        check_invariants: bool,
        /// Write the final world to this save directory.
        #[arg(long)]
        save_dir: Option<PathBuf>,
    },
    /// Check a pack and print every problem found.
    Validate {
        /// Pack directory.
        #[arg(long)]
        pack: PathBuf,
    },
    /// Rebuild a saved world from its seed and compare hashes.
    Replay {
        /// Pack directory.
        #[arg(long, default_value = "packs/napoleon")]
        pack: PathBuf,
        /// Save directory.
        #[arg(long)]
        save: PathBuf,
        /// Also run the saved world forward to this year (and the rebuilt one too).
        #[arg(long)]
        to_year: Option<u32>,
        /// Fail unless the rebuilt world has exactly the saved state.
        #[arg(long)]
        verify: bool,
    },
    /// Print the expression language's built-in functions as Markdown.
    Docs {
        /// What to document (`builtins`).
        topic: String,
    },
    /// Run a world and print why one person decided what they did, month by month.
    Trace {
        /// Pack directory.
        #[arg(long, default_value = "packs/napoleon")]
        pack: PathBuf,
        /// World seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
        /// Person number.
        #[arg(long)]
        person: u64,
        /// Years to follow them.
        #[arg(long, default_value_t = 2)]
        years: u32,
    },
    /// Write a Markdown report of a saved world from its event database.
    Tales {
        /// Pack directory.
        #[arg(long, default_value = "packs/napoleon")]
        pack: PathBuf,
        /// Save directory (holding `world.db`).
        #[arg(long)]
        save: PathBuf,
        /// The world report (the only kind in this version).
        #[arg(long)]
        world: bool,
        /// Write here instead of standard output.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Print one person (living or dead) from a save as TOML.
    Inspect {
        /// Pack directory.
        #[arg(long, default_value = "packs/napoleon")]
        pack: PathBuf,
        /// Save directory.
        #[arg(long)]
        save: PathBuf,
        /// Person number.
        #[arg(long)]
        person: u64,
    },
}

fn load(pack: &Path) -> Result<Arc<ContentDb>, String> {
    ie_content::load_pack(pack)
        .map(Arc::new)
        .map_err(|e| e.to_string())
}

/// Display text for the terminal client, resolved from the pack's text table.
fn text_bundle(db: &ContentDb, lang: &str) -> TextBundle {
    let table = {
        let mut m = db.text.clone();
        if let Some(over) = db.texts.get(lang) {
            m.extend(over.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        m
    };
    let t = |key: &str| table.get(key).map_or(key, String::as_str).to_string();
    TextBundle {
        world_name: t(&db.setup.name_key),
        days_per_year: db.calendar.days_per_year(),
        names: db.names.all.clone(),
        stages: db.stages.iter().map(|s| t(&s.label)).collect(),
        traits: db.traits.iter().map(|x| t(&x.label)).collect(),
        genes: db.genes.iter().map(|x| t(&x.label)).collect(),
        locations: db.locations.iter().map(|x| t(&x.label)).collect(),
        symbols: (0..db.symbols.len())
            .map(|i| db.symbols.name(u32::try_from(i).unwrap_or(0)).to_string())
            .collect(),
        needs: db.needs.iter().map(|x| t(&x.label)).collect(),
        actions: db.actions.iter().map(|x| t(&x.label)).collect(),
        goals: db.goals.iter().map(|x| t(&x.label)).collect(),
        roles: db.roles.iter().map(|x| t(&x.label)).collect(),
        storylets: db
            .storylets
            .iter()
            .map(|x| match &x.chronicle {
                Some((_, key)) => t(key),
                None => String::new(),
            })
            .collect(),
        causes: db
            .causes
            .iter()
            .map(|c| t(&format!("text.cause.{c}")))
            .map(|x| x.strip_prefix("text.cause.").unwrap_or(&x).to_string())
            .collect(),
        text: table.clone(),
    }
}

fn default_save_dir(home: Option<&Path>, db: &ContentDb, seed: u64) -> Result<PathBuf, String> {
    let paths = ie_paths(home).map_err(|e| e.to_string())?;
    let world = db.text(&db.setup.name_key).unwrap_or("world");
    Ok(paths
        .data
        .join("saves")
        .join(sanitize_filename(&format!("{world}-seed{seed}"))))
}

fn play(
    lang: &str,
    home: Option<&Path>,
    pack: &Path,
    seed: u64,
    save_dir: Option<PathBuf>,
    load_save: bool,
) -> Result<(), String> {
    let db = load(pack)?;
    let text = text_bundle(&db, lang);
    let dir = match save_dir {
        Some(d) => d,
        None => default_save_dir(home, &db, seed)?,
    };
    let (sim, store) = if load_save {
        WorldStore::load(&dir, Arc::clone(&db))
            .map_err(|e| format!("cannot load {}: {e}", dir.display()))?
    } else {
        let sim = Simulation::new(Arc::clone(&db), seed).map_err(|e| e.to_string())?;
        let store = WorldStore::create(&dir, &sim).map_err(|e| e.to_string())?;
        (sim, store)
    };
    let host = ie_host::Host::spawn(sim, Some(Box::new(store)), 10);
    let host = ie_tui::run(host, text).map_err(|e| format!("terminal error: {e}"))?;
    host.shutdown();
    Ok(())
}

fn gini(values: &mut [i64]) -> f64 {
    values.sort_unstable();
    let n = values.len() as f64;
    let total: f64 = values.iter().map(|v| *v as f64).sum();
    if values.is_empty() || total <= 0.0 {
        return 0.0;
    }
    let weighted: f64 = values
        .iter()
        .enumerate()
        .map(|(i, v)| (i as f64 + 1.0) * *v as f64)
        .sum();
    (2.0 * weighted) / (n * total) - (n + 1.0) / n
}

fn headless(
    pack: &Path,
    seed: u64,
    years: u32,
    report: Option<&Path>,
    check: bool,
    save_dir: Option<&Path>,
) -> Result<(), String> {
    let db = load(pack)?;
    let tpy = db.calendar.ticks_per_year();
    let mut sim = Simulation::new(Arc::clone(&db), seed).map_err(|e| e.to_string())?;
    let start = sim.now();
    let mut store = match save_dir {
        Some(d) => Some(WorldStore::create(d, &sim).map_err(|e| e.to_string())?),
        None => None,
    };
    let mut csv = String::from(
        "year,population,children,partnered,households,births,deaths,mean_age,max_generation,money_gini\n",
    );
    for y in 1..=years {
        let (born0, died0) = (sim.stats().total_born, sim.stats().total_died);
        sim.advance(start.saturating_add(u64::from(y) * tpy), &mut Unlimited);
        if let Some(st) = store.as_mut() {
            use ie_host::Persistence as _;
            st.record_events(&sim.drain_events());
        }
        if check {
            let problems = sim.check_invariants();
            if let Some(first) = problems.first() {
                return Err(format!(
                    "invariant violated in year {y}: {first} ({} problems)",
                    problems.len()
                ));
            }
        }
        let Some(ie_protocol::View::Summary(s)) =
            Some(sim.build_view(&ie_protocol::ViewRequest::Summary))
        else {
            continue;
        };
        let ages: Vec<u64> = sim
            .living()
            .map(|p| sim.now().saturating_since(p.born) / tpy)
            .collect();
        let mean_age = if ages.is_empty() {
            0.0
        } else {
            ages.iter().sum::<u64>() as f64 / ages.len() as f64
        };
        let mut money: Vec<i64> = sim.living().map(|p| p.money.0).collect();
        let _ = writeln!(
            csv,
            "{},{},{},{},{},{},{},{:.2},{},{:.3}",
            db.setup.start_year + y,
            s.population,
            s.children,
            s.partnered,
            s.households,
            sim.stats().total_born - born0,
            sim.stats().total_died - died0,
            mean_age,
            s.max_generation,
            gini(&mut money)
        );
    }
    let hash: String = sim
        .state_hash()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    println!(
        "{years} years, seed {seed}: population {}, state hash {hash}",
        sim.living().count()
    );
    if let Some(r) = report {
        if let Some(parent) = r.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(r, csv).map_err(|e| format!("cannot write {}: {e}", r.display()))?;
        println!("report written to {}", r.display());
    }
    if let (Some(d), Some(st)) = (save_dir, store.as_mut()) {
        use ie_host::Persistence as _;
        st.save(&sim)?;
        st.finish();
        println!("world saved to {}", d.display());
    }
    Ok(())
}

fn validate(pack: &Path) -> Result<(), String> {
    let db = load(pack)?;
    println!(
        "{}: OK ({} packs, {} genes, {} traits, {} locations)",
        pack.display(),
        db.packs.len(),
        db.genes.len(),
        db.traits.len(),
        db.locations.len()
    );
    Ok(())
}

fn hex(h: &[u8; 32]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn replay(pack: &Path, save: &Path, to_year: Option<u32>, verify: bool) -> Result<(), String> {
    let db = load(pack)?;
    let file = save.join(SAVE_FILE);
    let header = read_header(&file).map_err(|e| e.to_string())?;
    let mut saved = ie_persist::read_snapshot(&file, Arc::clone(&db)).map_err(|e| e.to_string())?;
    let mut rebuilt = Simulation::new(Arc::clone(&db), header.seed).map_err(|e| e.to_string())?;
    let journal: Vec<(SimTime, ie_protocol::Command)> =
        ie_persist::read_commands(&save.join(ie_persist::WORLD_DB))
            .into_iter()
            .filter(|(t, c)| {
                *t <= header.now
                    && matches!(
                        c,
                        ie_protocol::Command::Watch(_)
                            | ie_protocol::Command::Unwatch(_)
                            | ie_protocol::Command::Possess(_)
                            | ie_protocol::Command::ChooseStoryletOption { .. }
                            | ie_protocol::Command::Nudge { .. }
                    )
            })
            .collect();
    for (t, c) in &journal {
        rebuilt.advance(*t, &mut Unlimited);
        rebuilt.apply(c);
    }
    rebuilt.advance(header.now, &mut Unlimited);
    if !journal.is_empty() {
        println!("applied {} journaled commands", journal.len());
    }
    let year = db.calendar.date(header.now).year;
    println!(
        "save: seed {}, year {year}, state {}",
        header.seed,
        hex(&header.state_hash)
    );
    println!("rebuilt from seed: {}", hex(&rebuilt.state_hash()));
    if verify && rebuilt.state_hash() != header.state_hash {
        return Err("MISMATCH: the rebuilt world differs from the saved one".into());
    }
    if let Some(y) = to_year {
        let target = db.calendar.year_start(y);
        if target > header.now {
            saved.advance(target, &mut Unlimited);
            rebuilt.advance(target, &mut Unlimited);
            println!("year {y}: saved-then-run {}", hex(&saved.state_hash()));
            println!("year {y}: rebuilt-then-run {}", hex(&rebuilt.state_hash()));
            if verify && saved.state_hash() != rebuilt.state_hash() {
                return Err(format!("MISMATCH at year {y}"));
            }
        }
    }
    if verify {
        println!("verify OK");
    }
    Ok(())
}

fn inspect(pack: &Path, save: &Path, person: u64, lang: &str) -> Result<(), String> {
    let db = load(pack)?;
    let text = text_bundle(&db, lang);
    let sim = ie_persist::read_snapshot(&save.join(SAVE_FILE), Arc::clone(&db))
        .map_err(|e| e.to_string())?;
    let id = PersonId(person);
    let tpy = db.calendar.ticks_per_year();
    let name = |n| text.name(n).to_string();
    let date = |t: SimTime| {
        let d = db.calendar.date(t);
        format!("Y{}-{:02}-{:02}", d.year, d.month, d.day)
    };
    let mut out = String::new();
    let ids = |v: &[PersonId]| {
        v.iter()
            .map(|c| c.0.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let opt = |p: Option<PersonId>| p.map_or_else(|| "none".to_string(), |p| p.0.to_string());
    if let Some(p) = sim.person(id) {
        let _ = writeln!(
            out,
            "[person]\nid = {}\nstatus = \"alive\"\nname = \"{} {}\"\nsex = \"{:?}\"\nborn = \"{}\"\nage_years = {}\ngeneration = {}",
            id.0,
            name(p.given),
            name(p.family),
            p.sex,
            date(p.born),
            sim.now().saturating_since(p.born) / tpy,
            p.generation
        );
        let _ = writeln!(
            out,
            "stage = \"{}\"\nmother = \"{}\"\nfather = \"{}\"\npartner = \"{}\"\nchildren = [{}]",
            text.stages
                .get(usize::from(p.stage.0))
                .map_or("?", String::as_str),
            opt(p.mother),
            opt(p.father),
            opt(p.partner),
            ids(&p.children)
        );
        let _ = writeln!(
            out,
            "household = {}\nlocation = \"{}\"\nmoney = {}\nhealth = {}\nfrailty = {}\ndeath_scheduled = \"{}\"",
            p.household.0,
            text.locations
                .get(usize::from(p.location.0))
                .map_or("?", String::as_str),
            p.money.0,
            p.health,
            p.frailty,
            date(p.death_at)
        );
        let _ = writeln!(out, "\n[traits]");
        for (i, v) in p.traits.iter().enumerate() {
            let _ = writeln!(
                out,
                "{} = {v}",
                text.traits
                    .get(i)
                    .map_or("?", String::as_str)
                    .replace(' ', "_")
            );
        }
        let _ = writeln!(out, "\n[genes]");
        for (i, (a, b)) in p.genome.iter().enumerate() {
            let _ = writeln!(
                out,
                "\"{}\" = [{a}, {b}]",
                text.genes.get(i).map_or("?", String::as_str)
            );
        }
    } else if let Some(h) = sim.historical(id) {
        let _ = writeln!(
            out,
            "[person]\nid = {}\nstatus = \"dead\"\nname = \"{} {}\"\nsex = \"{:?}\"\nborn = \"{}\"\ndied = \"{}\"\ncause = \"{:?}\"\ngeneration = {}",
            id.0,
            name(h.given),
            name(h.family),
            h.sex,
            date(h.born),
            date(h.died),
            h.cause,
            h.generation
        );
        let _ = writeln!(
            out,
            "mother = \"{}\"\nfather = \"{}\"\npartner = \"{}\"\nchildren = [{}]",
            opt(h.mother),
            opt(h.father),
            opt(h.partner),
            ids(&h.children)
        );
    } else {
        return Err(format!("no person {person} in this save"));
    }
    print!("{out}");
    Ok(())
}

fn docs(topic: &str) -> Result<(), String> {
    match topic {
        "builtins" => {
            print!("{}", ie_expr::markdown_docs());
            Ok(())
        }
        other => Err(format!("unknown topic {other:?} (try: builtins)")),
    }
}

fn trace(pack: &Path, seed: u64, person: u64, years: u32, lang: &str) -> Result<(), String> {
    use ie_protocol::{Command, View, ViewRequest};
    let db = load(pack)?;
    let text = text_bundle(&db, lang);
    let tpy = db.calendar.ticks_per_year();
    let mut sim = Simulation::new(Arc::clone(&db), seed).map_err(|e| e.to_string())?;
    let id = PersonId(person);
    if sim.person(id).is_none() {
        return Err(format!(
            "no living person {person} at the start of this world"
        ));
    }
    sim.apply(&Command::Watch(id));
    let start = sim.now();
    let step = tpy / 12;
    let mut last: Option<SimTime> = None;
    for m in 1..=u64::from(years) * 12 {
        sim.advance(start.saturating_add(m * step), &mut Unlimited);
        let View::Explain(Some(e)) = sim.build_view(&ViewRequest::Explain(id)) else {
            if sim.person(id).is_none() {
                println!("{} has died.", person);
                break;
            }
            continue;
        };
        if last == Some(e.time) {
            continue;
        }
        last = Some(e.time);
        let d = db.calendar.date(e.time);
        println!(
            "--- Y{} {:02}-{:02}{}",
            d.year,
            d.month,
            d.day,
            if e.recomputed { " (recomputed)" } else { "" }
        );
        for (i, o) in e.options.iter().take(4).enumerate() {
            let mark = if e.chosen == Some(i) { ">" } else { " " };
            let name = text
                .actions
                .get(usize::from(o.action))
                .map_or("?", String::as_str);
            println!(
                "{mark} {name:<22} score {:>4} bonus {:>+5}",
                o.score, o.bonus
            );
            for (label, raw, out) in &o.factors {
                println!("      {label:<26} input {raw:>5} -> {out:>5}");
            }
        }
    }
    Ok(())
}

fn tales(
    pack: &Path,
    save: &Path,
    world: bool,
    out: Option<&Path>,
    lang: &str,
) -> Result<(), String> {
    if !world {
        return Err("choose a report: --world".into());
    }
    let db = load(pack)?;
    let text = text_bundle(&db, lang);
    let report = ie_tales::world_report(
        &save.join(ie_persist::WORLD_DB),
        &text,
        &ie_tales::TalesOptions::default(),
    )
    .map_err(|e| e.to_string())?;
    match out {
        Some(p) => {
            if let Some(parent) = p.parent().filter(|x| !x.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(p, report).map_err(|e| format!("cannot write {}: {e}", p.display()))?;
            println!("report written to {}", p.display());
        }
        None => print!("{report}"),
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let home = cli.home.as_deref();
    let result = match &cli.command {
        Cmd::Play {
            pack,
            seed,
            save_dir,
            load,
        } => play(&cli.lang, home, pack, *seed, save_dir.clone(), *load),
        Cmd::Headless {
            pack,
            seed,
            years,
            report,
            check_invariants,
            save_dir,
        } => headless(
            pack,
            *seed,
            *years,
            report.as_deref(),
            *check_invariants,
            save_dir.as_deref(),
        ),
        Cmd::Validate { pack } => validate(pack),
        Cmd::Replay {
            pack,
            save,
            to_year,
            verify,
        } => replay(pack, save, *to_year, *verify),
        Cmd::Inspect { pack, save, person } => inspect(pack, save, *person, &cli.lang),
        Cmd::Docs { topic } => docs(topic),
        Cmd::Trace {
            pack,
            seed,
            person,
            years,
        } => trace(pack, *seed, *person, *years, &cli.lang),
        Cmd::Tales {
            pack,
            save,
            world,
            out,
        } => tales(pack, save, *world, out.as_deref(), &cli.lang),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
