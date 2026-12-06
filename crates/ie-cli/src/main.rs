//! The `ie` binary: play, headless, validate, replay (docs/14 M1.1).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use ie_content::ContentDb;
use ie_protocol::TextBundle;
use ie_sim::Simulation;

#[derive(Parser)]
#[command(name = "ie", version, about = "Ingladibus Engine")]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the simulation in the terminal UI.
    Play {
        /// Pack directory.
        #[arg(long, default_value = "packs/hamlet")]
        pack: PathBuf,
        /// World seed.
        #[arg(long, default_value_t = 42)]
        seed: u64,
    },
    /// Check a pack and print every problem found.
    Validate {
        /// Pack directory.
        #[arg(long)]
        pack: PathBuf,
    },
}

fn load(pack: &Path) -> Result<Arc<ContentDb>, String> {
    ie_content::load_pack(pack)
        .map(Arc::new)
        .map_err(|e| e.to_string())
}

/// Display text for the terminal client, resolved from the pack's text table.
fn text_bundle(db: &ContentDb) -> TextBundle {
    let t = |key: &str| db.text(key).unwrap_or(key).to_string();
    TextBundle {
        world_name: t(&db.setup.name_key),
        days_per_year: db.calendar.days_per_year(),
        names: db.names.all.clone(),
        stages: db.stages.iter().map(|s| t(&s.label)).collect(),
        traits: db.traits.iter().map(|x| t(&x.label)).collect(),
        genes: db.genes.iter().map(|x| t(&x.label)).collect(),
        locations: db.locations.iter().map(|x| t(&x.label)).collect(),
        text: db.text.clone(),
    }
}

fn play(pack: &Path, seed: u64) -> Result<(), String> {
    let db = load(pack)?;
    let text = text_bundle(&db);
    let sim = Simulation::new(db, seed).map_err(|e| e.to_string())?;
    let host = ie_host::Host::spawn(sim, None, 0);
    let host = ie_tui::run(host, text).map_err(|e| format!("terminal error: {e}"))?;
    host.shutdown();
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

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Cmd::Play { pack, seed } => play(&pack, seed),
        Cmd::Validate { pack } => validate(&pack),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
