//! The SQLite event log and command journal, written by a batching thread so the simulation
//! never waits for the disk.

use std::path::Path;
use std::thread::JoinHandle;

use crossbeam_channel::{Sender, unbounded};
use ie_protocol::{Command, DomainEvent, EventKind};
use ie_types::SimTime;
use rusqlite::{Connection, params};

use crate::PersistError;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events (
    id INTEGER PRIMARY KEY,
    time INTEGER NOT NULL,
    importance INTEGER NOT NULL,
    kind TEXT NOT NULL,
    data BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS event_participants (
    event_id INTEGER NOT NULL,
    person INTEGER NOT NULL,
    role INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS event_participants_person ON event_participants(person, event_id);
CREATE TABLE IF NOT EXISTS commands (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    time INTEGER NOT NULL,
    data BLOB NOT NULL
);
";

enum Msg {
    Events(Vec<DomainEvent>),
    Command(SimTime, Command),
    Flush(Sender<Result<(), String>>),
    Finish,
}

/// Events a person took part in, oldest first, read straight from the database.
pub fn read_legend(path: &Path, person: ie_types::PersonId, limit: u32) -> Vec<DomainEvent> {
    let Ok(conn) = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let Ok(mut st) = conn.prepare(
        "SELECT e.data FROM events e JOIN (SELECT DISTINCT event_id FROM event_participants WHERE person = ?1) p ON p.event_id = e.id ORDER BY e.id DESC LIMIT ?2",
    ) else {
        return Vec::new();
    };
    let rows = st.query_map(params![i(person.0), i64::from(limit)], |r| {
        r.get::<_, Vec<u8>>(0)
    });
    let mut out: Vec<DomainEvent> = match rows {
        Ok(rows) => rows
            .flatten()
            .filter_map(|b| postcard::from_bytes::<DomainEvent>(&b).ok())
            .collect(),
        Err(_) => Vec::new(),
    };
    out.reverse();
    out
}

/// The command journal, oldest first. Replay applies the world-changing ones at their times.
pub fn read_commands(path: &Path) -> Vec<(SimTime, Command)> {
    let Ok(conn) = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let Ok(mut st) = conn.prepare("SELECT time, data FROM commands ORDER BY seq") else {
        return Vec::new();
    };
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)));
    match rows {
        Ok(rows) => rows
            .flatten()
            .filter_map(|(t, b)| {
                let cmd = postcard::from_bytes::<Command>(&b).ok()?;
                Some((SimTime(u64::try_from(t).ok()?), cmd))
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Handle to the writer thread.
#[derive(Debug)]
pub struct EventLog {
    tx: Sender<Msg>,
    join: Option<JoinHandle<()>>,
}

fn kind_name(k: &EventKind) -> &'static str {
    match k {
        EventKind::Born { .. } => "born",
        EventKind::Died { .. } => "died",
        EventKind::ComingOfAge { .. } => "coming_of_age",
        EventKind::Partnered { .. } => "partnered",
        EventKind::Inherited { .. } => "inherited",
        EventKind::Storylet { .. } => "storylet",
        EventKind::Moved { .. } => "moved",
        EventKind::RoleChanged { .. } => "role_changed",
        EventKind::RelationshipChanged { .. } => "relationship_changed",
        EventKind::DirectorIntervened { .. } => "director",
        EventKind::CommandRejected { .. } => "command_rejected",
    }
}

fn i(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn write_events(conn: &mut Connection, events: &[DomainEvent]) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    {
        let mut ev = tx.prepare_cached("INSERT OR REPLACE INTO events(id, time, importance, kind, data) VALUES (?1, ?2, ?3, ?4, ?5)").map_err(|e| e.to_string())?;
        let mut pa = tx
            .prepare_cached(
                "INSERT INTO event_participants(event_id, person, role) VALUES (?1, ?2, ?3)",
            )
            .map_err(|e| e.to_string())?;
        for e in events {
            let data = postcard::to_allocvec(e).map_err(|e| e.to_string())?;
            ev.execute(params![
                i(e.id.0),
                i(e.time.0),
                e.importance,
                kind_name(&e.kind),
                data
            ])
            .map_err(|e| e.to_string())?;
            for p in &e.participants {
                pa.execute(params![i(e.id.0), i(p.person.0), p.role as u8])
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

fn write_commands(conn: &mut Connection, cmds: &[(SimTime, Command)]) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    {
        let mut st = tx
            .prepare_cached("INSERT INTO commands(time, data) VALUES (?1, ?2)")
            .map_err(|e| e.to_string())?;
        for (t, c) in cmds {
            let data = postcard::to_allocvec(c).map_err(|e| e.to_string())?;
            st.execute(params![i(t.0), data])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

impl EventLog {
    /// Open (creating if needed) the database at `path` and drop everything the world being
    /// loaded has not yet produced: events with `id >= next_event` and commands after `now`.
    pub fn open(path: &Path, next_event: u64, now: SimTime) -> Result<EventLog, PersistError> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(SCHEMA)?;
        conn.execute(
            "DELETE FROM event_participants WHERE event_id >= ?1",
            params![i(next_event)],
        )?;
        conn.execute("DELETE FROM events WHERE id >= ?1", params![i(next_event)])?;
        conn.execute("DELETE FROM commands WHERE time > ?1", params![i(now.0)])?;
        let (tx, rx) = unbounded::<Msg>();
        let join = std::thread::Builder::new()
            .name("ie-log".into())
            .spawn(move || {
                let mut events: Vec<DomainEvent> = Vec::new();
                let mut cmds: Vec<(SimTime, Command)> = Vec::new();
                let mut failure: Option<String> = None;
                let flush = |conn: &mut Connection,
                             events: &mut Vec<DomainEvent>,
                             cmds: &mut Vec<(SimTime, Command)>,
                             failure: &mut Option<String>| {
                    if let Err(e) =
                        write_events(conn, events).and_then(|()| write_commands(conn, cmds))
                    {
                        *failure = Some(e);
                    }
                    events.clear();
                    cmds.clear();
                };
                loop {
                    match rx.recv_timeout(std::time::Duration::from_millis(250)) {
                        Ok(Msg::Events(mut e)) => {
                            events.append(&mut e);
                            if events.len() >= 2000 {
                                flush(&mut conn, &mut events, &mut cmds, &mut failure);
                            }
                        }
                        Ok(Msg::Command(t, c)) => cmds.push((t, c)),
                        Ok(Msg::Flush(ack)) => {
                            flush(&mut conn, &mut events, &mut cmds, &mut failure);
                            let _ = ack.send(failure.take().map_or(Ok(()), Err));
                        }
                        Ok(Msg::Finish)
                        | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                            flush(&mut conn, &mut events, &mut cmds, &mut failure);
                            return;
                        }
                        Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                            if !events.is_empty() || !cmds.is_empty() {
                                flush(&mut conn, &mut events, &mut cmds, &mut failure);
                            }
                        }
                    }
                }
            })
            .map_err(|e| PersistError::Io(e.to_string()))?;
        Ok(EventLog {
            tx,
            join: Some(join),
        })
    }

    /// Queue events for writing.
    pub fn events(&self, events: &[DomainEvent]) {
        let _ = self.tx.send(Msg::Events(events.to_vec()));
    }

    /// Queue a journal entry.
    pub fn command(&self, time: SimTime, command: &Command) {
        let _ = self.tx.send(Msg::Command(time, command.clone()));
    }

    /// Write everything queued so far and wait for it. Returns the first write error since the
    /// last flush, if any.
    pub fn flush(&self) -> Result<(), PersistError> {
        let (ack_tx, ack_rx) = crossbeam_channel::bounded(1);
        self.tx
            .send(Msg::Flush(ack_tx))
            .map_err(|_| PersistError::Db("log thread has stopped".into()))?;
        ack_rx
            .recv()
            .map_err(|_| PersistError::Db("log thread has stopped".into()))?
            .map_err(PersistError::Db)
    }

    /// Flush and stop the thread.
    pub fn finish(&mut self) {
        let _ = self.tx.send(Msg::Finish);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for EventLog {
    fn drop(&mut self) {
        self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ie_protocol::{EventId, Participant, ParticipantRole};
    use ie_types::{NameId, PersonId};

    fn ev(id: u64) -> DomainEvent {
        DomainEvent {
            id: EventId(id),
            time: SimTime(id * 10),
            importance: 30,
            kind: EventKind::ComingOfAge {
                person: PersonId(id),
            },
            participants: vec![Participant {
                person: PersonId(id),
                role: ParticipantRole::Actor,
                given: NameId(0),
                family: NameId(0),
            }],
            causes: Vec::new(),
        }
    }

    #[test]
    fn events_are_stored_and_reopening_truncates_the_future() {
        let dir = std::env::temp_dir().join(format!("ie-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("world.db");
        let log = EventLog::open(&path, 1, SimTime(0)).unwrap();
        log.events(&(1..=5).map(ev).collect::<Vec<_>>());
        log.command(SimTime(10), &Command::Pause);
        log.command(SimTime(99), &Command::Resume);
        log.flush().unwrap();
        drop(log);
        let log = EventLog::open(&path, 4, SimTime(50)).unwrap();
        log.flush().unwrap();
        drop(log);
        let c = Connection::open(&path).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))
            .unwrap();
        let p: i64 = c
            .query_row("SELECT COUNT(*) FROM event_participants", [], |r| r.get(0))
            .unwrap();
        let j: i64 = c
            .query_row("SELECT COUNT(*) FROM commands", [], |r| r.get(0))
            .unwrap();
        assert_eq!((n, p, j), (3, 3, 1));
        std::fs::remove_dir_all(dir).ok();
    }
}
