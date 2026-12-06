# 11 — Performance and scaling

## 1. Budgets and targets

Reference machine: mid-range laptop, 6–8 cores, 16 GB RAM, release build.

| Milestone | Living persons | Throughput target (headless) | Memory target |
|---|---|---|---|
| MVP1 | 1,000 | 100 sim years in < 10 s | < 200 MB after 300 years |
| MVP2 | 10,000 | 1 sim year in < 5 s (with full AI) | < 1 GB after 300 years |
| MVP3 | 50,000 (with LOD) | 1 sim year in < 10 s | < 2 GB after 500 years |

Interactive target at all milestones: UI stays at ≥ 20 FPS at any speed; pause takes effect within 50 ms.

Track these in `benches/` (criterion for micro-benchmarks) and `ie bench` (macro: fixed seed, fixed years, report sim-years/s, events/s, peak RSS). Record results per milestone in `docs/perf-log.md`.

## 2. Why the design is cheap

| Technique | Effect |
|---|---|
| Discrete-event scheduling (03 §2) | No per-tick loop over all people. Cost ∝ events, not time. |
| Lazy needs (04 §2) and lazy relationship decay (07 §2) | Values computed on read; idle people cost nothing. |
| Analytic threshold scheduling | Need crises and deaths scheduled exactly once, not polled. |
| Sampled death times (05 §2) | One sample per person instead of daily mortality rolls. |
| Decision buckets + rayon (03 §2) | Expensive scoring parallelized; writes sequential. |
| View subscriptions (09 §3) | UI cost ∝ what is on screen. |
| History compaction (§5) | Dead people leave the hot world. |

## 3. Memory layout

- `hecs` stores components in archetype columns: iteration over `(Needs, Activity)` is cache-friendly.
- Keep hot components small. Target ≤ 256 bytes of hot data per living person (Identity, Lineage pointer, Needs, Activity, Traits, Strategy, Vitality, Location, LOD). Put cold data (Memory, Beliefs, Goals) in separate components so hot queries don't drag them through cache.
- `SmallVec` for short lists; avoid `Vec` per person where the typical length is < 8.
- Names: interned (`NameId(u32)`), never `String` per person.
- Relationship graph: adjacency of `(PersonId, slot)` pairs in `SmallVec<[_; 16]>`; rel data in a central `Vec` with a free list.
- Measure with `dhat` (heap profiling) in a dedicated bench binary.

## 4. CPU hot paths (expected)

1. Utility scoring (actions × targets × considerations). Mitigations: action prefilter index by stage/role/location tag; target candidate cap; compile considerations to a flat `Vec<CurveOp>`; SIMD-friendly loops over `f32`; early reject when the running product falls below the current K-th best.
2. DSL evaluation in conditions. Mitigations: bytecode, constant folding at compile time, cache `requires` results per (person, action) within a decision bucket.
3. Kinship queries in courtship. Mitigation: LRU cache keyed by ordered pair; precompute ancestor sets (≤ 30 IDs for depth 4) per living adult, invalidated never (ancestors don't change).
4. Event log writes. Mitigation: separate thread, batched transactions, importance filter.

Profile before optimizing. `samply record target\release\ie.exe headless --pack packs\hamlet --seed 1 --years 200`.

## 5. History compaction

When a person dies:

```rust
pub struct HistoricalPerson {            // ~64–96 bytes in memory, more in SQLite record
    pub id: PersonId, pub given: NameId, pub family: NameId, pub sex: Sex,
    pub born: SimTime, pub died: SimTime, pub cause: CauseId,
    pub mother: Option<PersonId>, pub father: Option<PersonId>,
    pub generation: u32, pub household_at_death: Option<HouseholdKey>,
    pub strategy_lineage: StrategyLineageId, pub peak_reputation: Permille,
    pub notable: bool,                   // has chronicle entries above threshold
}
```

- In memory: keep compact records for all the dead needed by kinship (ancestors up to `kinship_depth` of any living person) and all `notable` persons. Others are evicted to SQLite only (`persons_hist`) and loaded on demand by views.
- Children lists of the dead are reconstructable from the `mother`/`father` index in SQLite.
- Relationships pointing to the dead are dropped by eviction policy over time.

## 6. Level of detail (MVP3)

| Tier | Who | Behavior |
|---|---|---|
| **Focus** | Player-possessed/followed/watched persons, their household and close relationships, people at the location the UI is viewing | Full AI, 15-min decision buckets, decision traces kept |
| **Active** | Everyone in loaded settlements | Full AI with coarser decision interval (e.g. 2h), fewer target candidates, no traces |
| **Dormant** | Persons in far-away settlements (multi-settlement worlds) | No utility AI. Daily routine approximated by role templates applied monthly (income, needs set to role-typical values). Lifecycle (birth, death, courtship, learning) still runs, at monthly granularity. |

- Tier changes happen at `LodReevaluate` (every sim day) and immediately when the UI subscribes to a location.
- Promotion from Dormant to Active: needs are reconstructed from role templates using the person's RNG stream (deterministic), then normal AI resumes.
- **Determinism caveat**: because the UI affects LOD, and LOD affects outcomes, UI subscriptions that affect LOD are **journaled as commands** (`Watch`, `Follow`, viewed location changes). Replay reproduces them. Headless runs use a fixed LOD policy.
- A whole-settlement **statistical tier** (cohort model, no individual persons) is post-MVP3.

## 7. Parallelism rules

- Use rayon only for: decision bucket scoring, yearly review (strategy learning), culture aggregate recompute, view building for large views.
- Never `par_iter` and mutate. Pattern: `let results: Vec<(PersonId, Outcome)> = ids.par_iter().map(|id| compute(&world, id)).collect(); results.sort_by_key(|r| r.0); for r in results { apply(&mut world, r) }`.
- Parallel phase threshold: below ~256 items, run sequentially (thread overhead dominates).

## 8. Speed control behavior

- If the requested speed can't be sustained, the host reports the **effective speed** (shown in the UI header). The world never freezes or skips; it just runs slower.
- At `Max`, the host publishes views at most every 33 ms and spends the rest in `advance`.
