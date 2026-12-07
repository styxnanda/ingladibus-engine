//! A world directory: the latest snapshot plus the event database. Implements the host's
//! [`Persistence`] hooks.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ie_content::ContentDb;
use ie_host::Persistence;
use ie_protocol::{Command, DomainEvent};
use ie_sim::Simulation;
use ie_types::SimTime;

use crate::{EventLog, PersistError, read_snapshot, write_snapshot};

/// File name of the snapshot inside a world directory.
pub const SAVE_FILE: &str = "world.iesave";
/// File name of the event database inside a world directory.
pub const WORLD_DB: &str = "world.db";

/// Everything saved for one world.
#[derive(Debug)]
pub struct WorldStore {
    dir: PathBuf,
    log: EventLog,
}

impl WorldStore {
    /// Start a store for `sim` in `dir` (created if missing). The database is trimmed to match
    /// the world's current position, so loading an older save never leaves "future" events behind.
    pub fn create(dir: &Path, sim: &Simulation) -> Result<WorldStore, PersistError> {
        std::fs::create_dir_all(dir)?;
        let log = EventLog::open(&dir.join(WORLD_DB), sim.next_event_id(), sim.now())?;
        Ok(WorldStore {
            dir: dir.to_path_buf(),
            log,
        })
    }

    /// Load the world saved in `dir`, then attach a store to it.
    pub fn load(
        dir: &Path,
        content: Arc<ContentDb>,
    ) -> Result<(Simulation, WorldStore), PersistError> {
        let sim = read_snapshot(&dir.join(SAVE_FILE), content)?;
        let store = WorldStore::create(dir, &sim)?;
        Ok((sim, store))
    }

    /// The event log, for inspection by tools.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Persistence for WorldStore {
    fn record_events(&mut self, events: &[DomainEvent]) {
        self.log.events(events);
    }

    fn record_command(&mut self, time: SimTime, command: &Command) {
        self.log.command(time, command);
    }

    fn save(&mut self, sim: &Simulation) -> Result<String, String> {
        // Events first: the snapshot must never be ahead of the log.
        self.log.flush().map_err(|e| e.to_string())?;
        let header = write_snapshot(&self.dir.join(SAVE_FILE), sim).map_err(|e| e.to_string())?;
        let year = sim.content().calendar.date(header.now).year;
        Ok(format!("saved year {year} to {}", self.dir.display()))
    }

    fn finish(&mut self) {
        self.log.finish();
    }

    fn legend(&mut self, person: ie_types::PersonId) -> Vec<DomainEvent> {
        if self.log.flush().is_err() {
            return Vec::new();
        }
        crate::read_legend(&self.dir.join(WORLD_DB), person, 300)
    }
}
