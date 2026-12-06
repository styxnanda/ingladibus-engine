# 03 — Simulation core

## 1. Time

```rust
/// Simulation time in ticks. 1 tick = 1 simulated minute.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug, Serialize, Deserialize)]
pub struct SimTime(pub u64);

pub const MINUTE: u64 = 1;
pub const HOUR: u64 = 60;
pub const DAY: u64 = 1_440;
```

- `u64` minutes covers ~35 trillion years. Overflow is not a concern.
- The **calendar** is pack-defined (`calendar.toml`): days per year, month names, season boundaries, epoch label ("Year 1 of the Founding"). The engine stores only ticks; calendar conversion is a pure function used by the protocol layer and content conditions.
- Default calendar in `packs/base`: 12 months × 30 days = 360 days/year (simple arithmetic; packs may override, e.g. 365 days).
- Durations in content are written with units: `"3d"`, `"8h"`, `"2y"`, parsed at load into ticks.

## 2. Discrete-event scheduler

The world advances by processing scheduled events in time order. Nothing "ticks every frame".

```rust
pub struct Scheduled {
    pub time: SimTime,
    pub seq: u64,          // global monotonic insertion counter → total, deterministic order
    pub kind: SimEventKind,
    pub token: Token,      // for cancellation
}
// Ordering: (time, seq) ascending. Implemented as BinaryHeap<Reverse<(SimTime, u64, Slot)>>
```

### Event kinds (initial set)

```rust
pub enum SimEventKind {
    Decide(PersonId),                 // person re-evaluates what to do
    ActionComplete(PersonId, ActionInstanceId),
    NeedThreshold(PersonId, NeedId),  // a need crosses a threshold (computed analytically)
    Birthday(PersonId),               // yearly: aging, life-stage transitions
    HealthCheck(PersonId),            // mortality / illness roll
    Conception(PersonId),             // (mother) pregnancy starts
    Birth(PersonId),                  // (mother) gives birth
    CourtshipTick(PersonId),
    YearlyReview(PersonId),           // strategy self-evaluation & social learning (06)
    DirectorTick,                     // drama manager pacing
    StoryletDue(StoryletInstanceId),
    WorldTick(WorldTickKind),         // seasons, harvests, market clearing
    LodReevaluate,                    // promote/demote LOD tiers
    Custom(ContentEventId, EntityRef) // scheduled by content effects
}
```

### Cancellation

Cancelling by removing from a binary heap is expensive. Use **lazy cancellation with tokens**:

- Each person has `schedule_gen: u32` per event channel (e.g. `decide_gen`).
- A scheduled event stores the generation it was created with.
- When popped, if `event.gen != person.decide_gen`, it is stale: drop it silently.
- To reschedule, bump the generation and push a new event.
- Track the stale ratio; if stale events exceed 50% of the heap, rebuild the heap (rare, deterministic because it's triggered by a deterministic count).

### Decision buckets (for parallelism)

`Decide` events are not processed one by one. They are rounded **up** to the next **decision bucket boundary** (default 15 sim minutes, pack-configurable). At a bucket boundary:

1. Collect all persons due to decide at this time.
2. Score their options **in parallel** with rayon against a read-only world (`&World`).
3. Sort the chosen actions by `PersonId`.
4. Apply them **sequentially**. If an action's preconditions no longer hold (because an earlier person in the same bucket took the last bread), the person falls back to their next-best option, re-validated in the same way.

All other events are processed individually and sequentially in `(time, seq)` order.

### `advance` loop

```rust
pub fn advance(&mut self, until: SimTime, budget: &mut dyn Budget) -> AdvanceResult {
    while let Some(t) = self.queue.peek_time() {
        if t > until { self.now = until; return AdvanceResult::ReachedTarget; }
        self.now = t;
        // Process EVERY event at time t (including ones scheduled at t during processing).
        while self.queue.peek_time() == Some(t) {
            let ev = self.queue.pop().unwrap_or_else(|| unreachable!());
            if self.is_stale(&ev) { continue; }
            self.dispatch(ev);
        }
        if budget.exhausted() { return AdvanceResult::BudgetExhausted; }
    }
    self.now = until;
    AdvanceResult::ReachedTarget
}
```

Events scheduled for "now" during processing are allowed (`time == now`) but never in the past. `schedule()` asserts `time >= now`.

## 3. Entities and storage

### Two kinds of storage

| What | Storage | Why |
|---|---|---|
| Living persons, items, active storylet instances | `hecs::World` | Many components, iterated in bulk. |
| Locations, households, factions, cultures | `SlotMap<Key, T>` arenas | Fewer, structured, referenced by key. |
| Relationships | Dedicated sparse graph (see 07 §2) | Pairwise data doesn't belong on either entity. |
| Historical (dead) persons | `Vec<HistoricalPerson>` indexed by `PersonId` range + compact records | Append-only, cold. |

### Stable IDs (never use `hecs::Entity` outside `ie-sim`)

```rust
pub struct PersonId(pub u64);  // monotonic, never reused, assigned at birth
```

- `World` holds `person_index: FxHashMap<PersonId, hecs::Entity>` for living persons.
- After death, the `PersonId` resolves to a `HistoricalPerson` record instead.
- `PersonRef` lookup returns `Living(Entity) | Historical(&HistoricalPerson) | Unknown`.
- Clients, saves, logs, and relationships always use `PersonId`.

### Person components (MVP1 subset marked ★)

| Component | Fields (summary) | Doc |
|---|---|---|
| ★ `Identity` | `id: PersonId, given: NameId, family: NameId, sex: Sex, born: SimTime, generation: u32` | 05 |
| ★ `Lineage` | `mother, father: Option<PersonId>, children: SmallVec<[PersonId; 4]>` | 05 |
| ★ `Genome` | `alleles: Box<[AllelePair]>` (pack gene table order) | 05 |
| ★ `Traits` | `values: SmallVec<[Permille; 12]>` expressed phenotype | 04 |
| ★ `Vitality` | `health: Permille, frailty: Permille, death_at: SimTime (sampled), death_gen: u32` | 05 |
| ★ `LifeStage` | `stage: StageId, next_at: SimTime` | 05 |
| ★ `Partnership` | `partner: Option<PersonId>, since: SimTime` | 05 |
| ★ `Fertility` | `pregnant_until: Option<SimTime>, father: Option<PersonId>` | 05 |
| `Needs` | lazy need states (04 §2) | 04 |
| `Activity` | current action instance, started, ends | 04 |
| `Memory` | bounded episodic ring buffer | 04 |
| `Beliefs` | known facts about others (sparse) | 04 |
| `Strategy` | strategy genome (06) | 06 |
| `Location` | `at: LocationKey` | 07 |
| `Membership` | `household: Option<HouseholdKey>, factions: SmallVec<[FactionKey; 2]>` | 07 |
| `Wealth` | `money: Money, assets: SmallVec<[AssetRef; 4]>` | 07 |
| `Occupation` | `role: RoleId, employer: Option<EntityRef>, skill: Permille` | 07 |
| `Tags` | interned tag bitset / small set | 08 |
| `Lod` | `tier: LodTier` | 11 |
| `Schedule` | per-channel generations for lazy cancellation | §2 |

## 4. Numeric types

```rust
/// 0..=1000 representing 0.0..=1.0. Used for needs, traits, health, affinity magnitudes.
#[derive(Copy, Clone, Eq, Ord, ...)] pub struct Permille(pub u16);
/// Signed variant -1000..=1000 for affinity, mood.
pub struct SPermille(pub i16);
/// Money in the smallest currency unit, saturating arithmetic.
pub struct Money(pub i64);
```

- Persistent state: integers and these newtypes only.
- Utility scoring may use `f32` internally (fast, vectorizable). Scores are converted to `u32` "score units" (`(score * 1e6) as u32`) before any comparison that decides an outcome. Ties broken by action index, then by RNG draw.

## 5. Random numbers

```rust
pub enum Purpose { Mortality = 1, Mating = 2, Conception = 3, Genetics = 4, Decision = 5, Storylet = 6, Director = 7, Learning = 8, Naming = 9, WorldGen = 10, /* ... append only ... */ }

/// Deterministic, independent RNG stream.
pub fn stream(root_seed: u64, purpose: Purpose, entity: u64, salt: u64) -> ChaCha8Rng {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&root_seed.to_le_bytes());
    key[8..16].copy_from_slice(&(purpose as u64).to_le_bytes());
    key[16..24].copy_from_slice(&entity.to_le_bytes());
    key[24..32].copy_from_slice(&salt.to_le_bytes());
    ChaCha8Rng::from_seed(*blake3::hash(&key).as_bytes())
}
```

- `salt` is usually the event's `SimTime` or a per-entity counter, so every draw is reproducible independently of processing order.
- This is what makes parallel scoring deterministic: each person's decision RNG depends only on (seed, purpose, person, time), not on which thread ran first.
- `Purpose` values are **append-only**; reordering them changes every world.

## 6. Determinism rules (checklist)

1. No wall clock, no OS entropy, no thread identity in `ie-sim`.
2. All RNG through `stream(...)`.
3. Never let `HashMap`/`HashSet` iteration order affect state. Lookup is fine.
4. Parallel phases are read-only; writes happen in a sorted sequential phase.
5. Float transcendentals through `libm`. No `-ffast-math`-style flags. Avoid reductions in parallel (sum in sorted order sequentially).
6. Event order is total: `(time, seq)`. `seq` is a sim-owned counter included in snapshots.
7. Commands are applied only at boundaries and journaled with `(sim_time, seq)` (01 §6).
8. Content load order is deterministic: packs in manifest order, files sorted by path, defs sorted by ID.
9. String interning must not leak into results: interned IDs are assigned in sorted content order at load, and runtime-interned names (generated names) are assigned in event order.
10. A golden test (12 §3) catches violations. Treat any unexplained hash change as a bug.

Required guarantee: **same binary + same packs + same seed + same command journal = identical state hash**, on Windows, macOS and Linux, on both x86_64 and arm64 (see `16-cross-platform.md` §3).

## 7. Systems (dispatch targets)

Systems are plain functions grouped in modules, called by `dispatch`:

```
ie-sim/src/
├─ world.rs          # World struct, person index, arenas
├─ schedule.rs       # queue, tokens, buckets
├─ dispatch.rs       # match on SimEventKind → system fn
├─ lifecycle/        # aging, mortality, courtship, conception, birth, death, compaction (05)
├─ needs.rs          # lazy needs (04)
├─ ai/               # utility scoring, actions, planner, memory, beliefs, why-trace (04)
├─ culture/          # strategy genome, learning, culture aggregates (06)
├─ society/          # locations, relationships, households, factions, economy (07)
├─ narrative/        # storylets, director, chronicle (08)
├─ lod.rs            # tiers (11)
├─ views.rs          # build_view (09)
├─ invariants.rs     # consistency checks (12)
└─ hash.rs           # canonical state hash
```

System signature convention:

```rust
pub(crate) fn on_birthday(ctx: &mut Ctx, person: PersonId);
// Ctx bundles &mut World, &ContentDb, &mut Scheduler, &mut EventSink, now, root_seed.
```

Systems never call each other in long chains. If a system wants another to run, it schedules an event (possibly at `now`). This keeps the flow inspectable and the order explicit.
