# 10 — Persistence, replay and timeline branching

## 1. What is stored

| Artifact | Format | Location | Purpose |
|---|---|---|---|
| **Snapshot** | `postcard` + `zstd`, with header | `saves/<world>/snap_<tick>.iesnap` | Full world state at a moment |
| **Command journal** | SQLite table | `saves/<world>/world.db` | Every command with `(sim_time, seq)` → exact replay |
| **Event log** | SQLite table | same db | All domain events (chronicle, stats, history views) |
| **Historical persons** | SQLite table + in-memory compact records | same db | Dead people, legends, lineage |
| **World manifest** | TOML | `saves/<world>/world.toml` | Seed, engine version, pack IDs+versions+content hashes, branch parent |

A "save" is the folder. Saving = writing a new snapshot + flushing the db. Autosave every N sim years (default 10) and on quit.

## 2. Snapshot format

```
magic "IESNAP\0\0" | format_version u32 | engine_version semver string
content_hash [32] | root_seed u64 | sim_time u64 | state_hash [32]
zstd( postcard( WorldSnapshot ) )
```

- `WorldSnapshot` is a plain serde struct produced by `Simulation::snapshot()`: ECS components exported as sorted `(PersonId, components)` rows (not raw `hecs` layout), arenas, relationship graph, scheduler queue (including `seq` counter and generations), culture aggregates, director state, ID counters.
- On load: verify magic, versions, `content_hash` against loaded packs (mismatch → refuse unless `--force-content-mismatch`, which warns that determinism is lost), decompress with a max decompressed size (default 2 GiB), deserialize, rebuild indexes, verify `state_hash`.
- Save files are **untrusted input** (people share saves): bounded sizes, no panics, fuzzed (`fuzz/snapshot_load`).

### Versioning
- `format_version` bumps on any layout change. Keep migration functions `migrate_vN_to_vN+1` for at least the previous two versions during development; after 1.0, indefinitely.

## 3. SQLite schema (`world.db`)

```sql
PRAGMA journal_mode = WAL;  PRAGMA synchronous = NORMAL;

CREATE TABLE meta (key TEXT PRIMARY KEY, value BLOB);

CREATE TABLE commands (
  branch_id INTEGER NOT NULL, sim_time INTEGER NOT NULL, seq INTEGER NOT NULL,
  payload BLOB NOT NULL,                   -- postcard(Command)
  PRIMARY KEY (branch_id, sim_time, seq));

CREATE TABLE events (
  branch_id INTEGER NOT NULL, id INTEGER NOT NULL, sim_time INTEGER NOT NULL,
  kind INTEGER NOT NULL, importance INTEGER NOT NULL,
  subject1 INTEGER, subject2 INTEGER,      -- PersonIds for indexing
  payload BLOB NOT NULL,                   -- postcard(DomainEvent)
  PRIMARY KEY (branch_id, id));
CREATE INDEX events_time ON events(branch_id, sim_time);
CREATE INDEX events_subj1 ON events(branch_id, subject1);
CREATE INDEX events_subj2 ON events(branch_id, subject2);
CREATE INDEX events_important ON events(branch_id, importance) WHERE importance >= 50;

CREATE TABLE persons_hist (
  branch_id INTEGER NOT NULL, person_id INTEGER NOT NULL,
  born INTEGER, died INTEGER, mother INTEGER, father INTEGER,
  family_name INTEGER, given_name INTEGER, generation INTEGER,
  record BLOB NOT NULL,                    -- postcard(HistoricalPerson)
  PRIMARY KEY (branch_id, person_id));

CREATE TABLE branches (
  branch_id INTEGER PRIMARY KEY, parent_branch INTEGER, fork_time INTEGER,
  fork_reason TEXT, created_wall TEXT);

CREATE TABLE stats (branch_id INTEGER, metric INTEGER, sim_time INTEGER, value INTEGER,
  PRIMARY KEY (branch_id, metric, sim_time));   -- yearly samples for the Stats screen;
                                                -- metrics include culture axis means and settlement/title ownership (needed by Tales)

CREATE TABLE event_participants (               -- who was involved in each event, for Tales attribution (15 §6.2)
  branch_id INTEGER NOT NULL, event_id INTEGER NOT NULL, person_id INTEGER NOT NULL, role INTEGER NOT NULL,
  PRIMARY KEY (branch_id, event_id, person_id));
CREATE INDEX ep_person ON event_participants(branch_id, person_id);

CREATE TABLE baselines (                        -- counterfactual runs for Tales (15 §6.3)
  branch_id INTEGER NOT NULL, protagonist INTEGER NOT NULL, run INTEGER NOT NULL,
  horizon_years INTEGER NOT NULL, metric INTEGER NOT NULL, value INTEGER NOT NULL,
  PRIMARY KEY (branch_id, protagonist, run, horizon_years, metric));
```

- The writer thread batches inserts (transaction per ~5,000 events or 250 ms).
- Events with `importance` below a pack threshold (e.g. `ActionStarted`) are **not** persisted unless the person was watched (configurable), to keep the db size reasonable over centuries.

## 4. Replay

Replay = load the base snapshot (or initial setup) + seed, then advance while applying journaled commands at their `(sim_time, seq)`.

```powershell
ie replay --save saves\sukamaju --to-year 120 --verify
```

`--verify` compares `state_hash` at every stored snapshot along the way and the final hash. Uses:
- Reproducing bugs ("crash at year 143 with seed 42": replay to year 142, attach debugger).
- Verifying determinism in CI (12 §3).
- Rebuilding derived data (re-generate the event log after changing chronicle rules).

## 5. Timeline branching (MVP3 signature feature)

The player can fork history: "what if...?".

1. Player opens History, selects a past moment `T` (or uses `B` at the present).
2. Host finds the latest snapshot at or before `T` on the current branch, loads it into a **new** `Simulation`, and replays journaled commands up to `T` (deterministic, so the state at `T` is exact).
3. A new `branch_id` is created with `parent_branch` and `fork_time = T`.
4. To make the branch diverge, the player either issues a command (an intervention, a nudge, possessing someone) or chooses "reroll fate", which sets a **branch salt** mixed into the RNG `salt` for events after `T` (`stream(seed, purpose, entity, salt ^ branch_salt)`).
5. Both branches share history before `T` (events with `sim_time ≤ T` are read from the parent branch via the `branches` chain), so storage cost is only the divergent part.
6. Compare view (MVP3 basic): side-by-side stats and "where are they now" for selected persons across two branches.

Snapshot cadence matters for branching speed: keep a snapshot every 10 sim years plus the most recent autosave; replay from the nearest snapshot to `T` takes at most 10 years of simulation (target < 5 seconds at hamlet scale).
