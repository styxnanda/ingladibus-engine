# 01 — Architecture

## 1. Layers

```
┌──────────────────────────────────────────────────────────────────┐
│ Clients:   ie-tui (terminal)   | future: Bevy/Godot/Unity client │
├──────────────────────────────────────────────────────────────────┤
│ ie-host:   runs the sim thread, command channel, view publishing │
├──────────────────────────────────────────────────────────────────┤
│ ie-protocol: Command, DomainEvent, ViewRequest, View (pure data) │
├──────────────────────────────────────────────────────────────────┤
│ ie-persist: saves, command journal, event log (SQLite), replay   │
├──────────────────────────────────────────────────────────────────┤
│ ie-sim:    world, scheduler, systems, AI, lifecycle, culture     │
├──────────────────────────────────────────────────────────────────┤
│ ie-content: pack loading, schema validation, DSL, storylets      │
├──────────────────────────────────────────────────────────────────┤
│ ie-types:  IDs, SimTime, fixed-point, RNG streams, interning     │
└──────────────────────────────────────────────────────────────────┘
```

The simulation core (`ie-sim` + below) is a pure library: no threads, no IO, no clock, no terminal. It advances when told to and returns what happened. Everything else wraps it.

## 2. Repository layout

```
ingladibus/
├─ Cargo.toml                 # workspace, shared [workspace.dependencies], lints
├─ rust-toolchain.toml        # pinned stable toolchain
├─ CLAUDE.md, README.md
├─ docs/
├─ crates/
│  ├─ ie-types/      # no deps except serde, blake3, rand_chacha, directories, unicode-normalization,
│  │                 #   unicode-segmentation, libm, smallvec (ADR-015, ADR-016)
│  ├─ ie-content/    # depends: ie-types
│  ├─ ie-sim/        # depends: ie-types, ie-content, ie-protocol (ADR-013)
│  ├─ ie-persist/    # depends: ie-types, ie-sim, ie-protocol
│  ├─ ie-protocol/   # depends: ie-types ONLY
│  ├─ ie-host/       # depends: ie-sim, ie-persist, ie-protocol
│  ├─ ie-tui/        # depends: ie-protocol, ie-host (NOT ie-sim)
│  ├─ ie-script/     # MVP3: Rhai bindings, depends: ie-types, ie-content
│  ├─ ie-tales/      # M2.8+: world and player reports (Markdown/PDF); reads world.db read-only
│  ├─ xtask/         # cross-platform dev automation: cargo xtask ci | check-layering | golden | schema | release
│  └─ ie-cli/        # binary "ie": play, headless, validate, replay, branch
├─ packs/
│  ├─ base/          # engine-level shared definitions (calendar defaults, core needs)
│  ├─ napoleon/      # MVP1–2 reference scenario: nobles of Napoleonic Europe
│  ├─ metro/         # MVP3: modern city
│  └─ colony/        # MVP3: sci-fi outpost
├─ tests/golden/     # golden determinism hashes
├─ benches/
└─ fuzz/             # cargo-fuzz targets (content parser, save loader, DSL)
```

Start MVP1 with only `ie-types`, `ie-content`, `ie-sim`, `ie-protocol`, `ie-host`, `ie-tui`, `ie-cli`. Add `ie-persist` in M1.5 and `ie-script` in MVP3.

## 3. Dependency rules (enforced)

- `ie-protocol` depends only on `ie-types` and `serde`. It is the contract every client compiles against.
- `ie-tui` never has a **direct** dependency on `ie-sim`; it reaches the simulation only through `ie-host` and `ie-protocol`. (A transitive dependency through `ie-host` is expected, so a plain `cargo tree -i` check would be wrong.) Enforce with `cargo xtask check-layering`, which reads `cargo metadata` and fails if `ie-tui` or `ie-protocol` lists `ie-sim` as a direct dependency, or if `ie-tales` lists `ie-sim` or `ie-persist`.
- `ie-tales` reads `world.db` read-only with its own queries and depends only on `ie-types`, `ie-protocol` and `ie-content`. Counterfactual baseline runs are orchestrated by `ie-cli` (which may use `ie-host`) and stored for Tales to read.
- `ie-sim` must not depend on `std::thread`, `std::time`, `std::fs`, `std::net`. Add a clippy `disallowed-methods`/`disallowed-types` config in `clippy.toml`:

```toml
disallowed-types = [
  { path = "std::time::Instant", reason = "sim must use SimTime" },
  { path = "std::time::SystemTime", reason = "sim must use SimTime" },
  { path = "std::collections::HashMap", reason = "use BTreeMap/IndexMap/FxHashMap with sorted iteration (see 03 §6)" },
]
disallowed-methods = [
  { path = "rand::thread_rng", reason = "use ie_types::rng::stream" },
  { path = "f32::exp", reason = "use libm::expf" },
  { path = "f64::exp", reason = "use libm::exp" },
  { path = "f32::powf", reason = "use libm::powf" },
  { path = "f32::ln", reason = "use libm::logf" },
]
```

(The `HashMap` ban applies to `ie-sim` only; place this `clippy.toml` in `crates/ie-sim/`. Use `rustc_hash::FxHashMap` for lookup-only maps, never iterate them for results.)

## 4. The core API (what `ie-sim` exposes)

```rust
pub struct Simulation { /* world, queue, content, rng root, clock */ }

impl Simulation {
    pub fn new(content: Arc<ContentDb>, seed: u64, setup: WorldSetup) -> Result<Self, SimError>;

    /// Process every scheduled event with time <= `until`, never stopping mid-timestamp.
    /// Returns early (with `Budget::Exhausted`) between timestamps if `budget` says so.
    pub fn advance(&mut self, until: SimTime, budget: &mut dyn Budget) -> AdvanceResult;

    /// Apply a command at the current boundary. Deterministic and journaled by the host.
    pub fn apply(&mut self, cmd: &protocol::Command) -> Result<(), CommandError>;

    /// Drain domain events produced since the last call.
    pub fn drain_events(&mut self) -> Vec<protocol::DomainEvent>;

    /// Build a view for a client request (read-only).
    pub fn build_view(&self, req: &protocol::ViewRequest) -> protocol::View;

    pub fn now(&self) -> SimTime;
    pub fn state_hash(&self) -> [u8; 32];          // blake3 over canonical state
    pub fn snapshot(&self) -> WorldSnapshot;        // serializable
    pub fn restore(content: Arc<ContentDb>, s: WorldSnapshot) -> Result<Self, SimError>;
}
```

`Budget` is a trait so the host can pass a wall-clock budget while headless runs and tests pass `Unlimited`. The sim itself never reads a clock; it only asks the budget "may I continue?" between timestamps.

## 5. Threading model (inside `ie-host`)

```
 UI thread (ie-tui)                       Sim thread (ie-host::run)
 ──────────────────                       ─────────────────────────
 key press ──► Command ──crossbeam──────► apply at boundary, journal it
 view subscriptions ──► ViewRequest set ─► build views after each advance
 render @ ~30 FPS ◄── ArcSwap<ViewSet> ◄── publish latest ViewSet
 event log ◄── crossbeam (bounded) ◄────── DomainEvents (lossy for UI only)
                                           └─► ie-persist writer thread (lossless)
```

- One sim thread owns the `Simulation` exclusively. No `Arc<Mutex<World>>` anywhere.
- Commands: `crossbeam_channel::unbounded`. Commands are small and rare.
- Views: `arc_swap::ArcSwap<ViewSet>`. The UI always reads the latest complete set; no locks, no tearing.
- Domain events to UI: bounded channel; if the UI lags, the oldest events are dropped and the UI shows "N events skipped". The UI can always re-query the event log from persistence.
- Domain events to persistence: a separate unbounded channel to a writer thread that batches inserts into SQLite. This one must be lossless.
- rayon's global pool is used inside `Simulation::advance` for read-only parallel phases (see `11-performance-and-scaling.md`).

### The host loop

```rust
loop {
    // 1. Commands at boundary
    for cmd in rx.try_iter() { journal.record(sim.now(), seq.next(), &cmd); sim.apply(&cmd)?; clock.on_command(&cmd); }

    if clock.paused() {
        // Block until a command arrives; zero CPU while paused.
        match rx.recv_timeout(Duration::from_millis(100)) { Ok(cmd) => { /* same as above */ } Err(_) => {} }
        publish_views_if_subscriptions_changed();
        continue;
    }

    // 2. Advance
    let target = clock.target_sim_time(Instant::now());       // speed * wall delta, capped
    let mut budget = WallBudget::new(Duration::from_millis(12));
    let r = sim.advance(target, &mut budget);
    clock.report_progress(sim.now(), r);                     // computes effective speed

    // 3. Outputs
    let events = sim.drain_events();
    persist_tx.send(events.clone())?;
    ui_events.send_lossy(events);
    views.store(Arc::new(sim_build_views(&sim, &subscriptions)));

    if clock.step_complete(sim.now()) { clock.pause(); }
}
```

Speed `max` means "advance as fast as possible": the target is unbounded and the loop yields only to publish views every ~33 ms.

## 6. Command timing (exact definition, needed for replay)

`advance` processes all events at a timestamp `t` before returning, so returns happen only *between* timestamps. A command applied after `advance` returns is recorded as `(sim_time = sim.now(), seq)` where `sim.now()` is the last fully processed timestamp. During replay, after all events at `sim_time` are processed, the journal applies every command with that `sim_time` in `seq` order, before any event at a later time. This makes live play and replay identical.

## 7. Error handling

- Library crates: `thiserror` enums per crate (`ContentError`, `SimError`, `PersistError`).
- Binaries: `anyhow` at the top level.
- Invariant violations inside the sim in debug builds: `debug_assert!` plus the invariant checker (see `12-testing-and-tooling.md`). In release: log via `tracing::error!` and continue if recoverable.
