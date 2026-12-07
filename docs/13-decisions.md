# 13 — Architecture decision records (ADRs) and open questions

Format: context → decision → consequences. Add new ADRs at the end; never delete, mark superseded instead.

## ADR-001: Rust for the core
- **Context**: Long-running simulation with many agents; memory and CPU efficiency matter; multithreading must be safe.
- **Decision**: Rust (stable, edition 2024) for all engine crates.
- **Consequences**: Strong safety and performance; slower iteration than Python. Prototype dynamics in headless Rust with CSV output instead of a separate Python prototype, to avoid porting cost.

## ADR-002: Real-time with pause, variable speed
- **Context**: Owner wants a world that lives on its own until paused/stopped, with the player able to inspect and act.
- **Decision**: Simulation clock with speeds x1–x1000 and Max; pause; step-by-day and step-to-next-notable-event give a turn-based mode.
- **Consequences**: Requires sim thread + snapshot views (ADR-007) and deterministic command timing (01 §6).

## ADR-003: Discrete-event scheduling over fixed ticks
- **Context**: Centuries of simulated time; most people are doing nothing interesting most of the time.
- **Decision**: Priority queue of timestamped events; lazy needs; analytic threshold scheduling; decision buckets for parallel scoring.
- **Consequences**: Very cheap quiet periods; more complex reasoning about "what triggers re-evaluation". Every system must schedule its own follow-ups.

## ADR-004: `hecs` for entity storage, stable `PersonId`s
- **Context**: Need flexible components without imposing an engine schedule.
- **Decision**: `hecs` internally; stable monotonic `PersonId(u64)` externally; `hecs::Entity` never leaves `ie-sim`.
- **Consequences**: Snapshots export sorted rows, not raw ECS layout. Swapping ECS later is contained.
- **Alternative considered**: `bevy_ecs` standalone (heavier, scheduler-centric), custom SoA (more work up front).

## ADR-005: Integer/fixed-point persistent state, `libm` for floats
- **Context**: Determinism across runs and platforms.
- **Decision**: `Permille`, `SPermille`, `Money` for state; `f32` only in transient scoring; transcendentals via `libm`.
- **Consequences**: Some ergonomics cost; strong determinism.

## ADR-006: TOML packs + typed expression DSL; Rhai for complex scripts (MVP3)
- **Context**: Genre-agnostic content authored by humans and AI; safe modding.
- **Decision**: TOML defs with JSON Schemas; custom compiled DSL for conditions/effects; Rhai sandboxed for advanced logic.
- **Consequences**: Must build and maintain a small language (parser, type checker, bytecode). Pays off in safety, speed and good error messages.

## ADR-007: Sim thread + command channel + ArcSwap view snapshots
- **Context**: UI must stay responsive at any speed and never see half-updated state.
- **Decision**: Exclusive sim thread; commands via crossbeam; views published via `ArcSwap`; subscriptions limit view building.
- **Consequences**: No locks on world state; clients are decoupled; same model extends to out-of-process clients.

## ADR-008: postcard+zstd snapshots, SQLite for logs and history
- **Context**: Centuries of history, fast save/load, queryable chronicle.
- **Decision**: Snapshots as compressed postcard; command journal, events and historical persons in SQLite (WAL).
- **Consequences**: Two storage formats to maintain; history queries are cheap and don't burden the live world.

## ADR-009: Terminal-first; protocol crate as the only client contract
- **Context**: Owner wants a DOS-style game now and graphics later.
- **Decision**: `ie-protocol` with no dependency on `ie-sim`; `ie-tui` is the first client.
- **Consequences**: Graphics clients (Bevy/Godot/Unity) later require no engine changes.

## ADR-010: Dual inheritance strategy evolution as the signature feature
- **Context**: Need a feature that distinguishes IE from existing life sims and engines.
- **Decision**: Strategy genome with vertical, payoff-biased, conformist and exploratory transmission (06).
- **Consequences**: Requires success metric, beliefs, culture aggregates, and strong tooling to make dynamics visible and tunable.

## ADR-011: Tales, deterministic reports with counterfactual impact measurement
- **Context**: A signature feature wanted: two reports per playthrough (world chronology, player's life) with a measured impact and legacy, and tiered documentary titles.
- **Decision**: New read-only crate `ie-tales` that builds a document model from recorded events (collect, segment, detect arcs, rank, compose, render) with Markdown always and PDF via Typst. Impact is a weighted score including counterfactual baseline runs ("the world without the player's choices") using timeline branching. Prose is template-driven with every sentence tied to source event IDs; an LLM narrator is optional, post-MVP3, never decides facts.
- **Consequences**: Requires `event_participants`, richer stats samples, and a `baselines` table. Final verdicts need a settling period after death. Template prose is formulaic until grammar content grows. Counterfactual results are statistical and may honestly report "no measurable difference".

## ADR-012: Windows, macOS and Linux are Tier 1, including arm64 determinism
- **Context**: The engine must be buildable, runnable and playable on all three desktop OSes, with portable saves and reports.
- **Decision**: Tier 1 targets are Windows x64, macOS arm64 and x64, Linux x64. Determinism (golden hashes, replay, reports) is required to match across all of them. This replaces the earlier "ARM best effort" stance, because Apple Silicon is ARM. Float use is restricted to IEEE-exact operations plus `libm`; automation is a Rust `xtask` crate; default packs are embedded in the binary.
- **Consequences**: A C toolchain is needed to build (SQLite and zstd compile C). CI matrix is larger. Terminal UI is limited to 16 ANSI colors, Unicode box drawing and shortcut-free key rules. Code signing is deferred.

## ADR-013: `ie-sim` depends on `ie-protocol`
- **Context**: `01-architecture.md` §4 gives `Simulation::apply(&protocol::Command)`, `drain_events() -> Vec<protocol::DomainEvent>` and `build_view(...) -> protocol::View`, but §2 listed `ie-sim` as depending only on `ie-types` and `ie-content`.
- **Decision**: `ie-sim` depends on `ie-types`, `ie-content` and `ie-protocol`. No cycle: `ie-protocol` depends only on `ie-types` and `serde`.
- **Consequences**: The simulation speaks protocol types directly; no translation layer in `ie-host`. `cargo xtask check-layering` still forbids `ie-protocol -> ie-sim`.

### Slice 1 clarifications (M1.1)
- Toolchain is pinned to an exact stable release (1.100.1), following `02-tech-stack.md`.
- `HashSet` is banned in `ie-sim` alongside `HashMap` (CLAUDE.md determinism rule); `rand::rng` is banned alongside `rand::thread_rng` (renamed in rand 0.9).
- Pack validation in `cargo xtask ci` (16 §9) is deferred to M1.3, when packs exist.

## ADR-014: Duration parsing and numeric newtypes (M1.1 slice 2)
- **Context**: `03-simulation-core.md` §1 says durations like `"2y"` are parsed into ticks at pack load, but a year is pack-defined (360 days by default), so the parser cannot know it alone. §4 shows `Permille(pub u16)`, which would allow out-of-range values.
- **Decision**:
  - `ie_types::parse_duration(s, days_per_year) -> Result<u64, DurationError>`: the caller passes the pack calendar's year length; `ie-types` has no built-in calendar. `DEFAULT_DAYS_PER_YEAR = 360` is a constant for callers and tests. `days_per_year == 0` is an error. Grammar: ASCII digits plus exactly one of `m`, `h`, `d`, `y` (lowercase, no sign, spaces, decimals or compound forms like `1y6d`). Result is plain `u64` ticks, checked for overflow.
  - `Permille` and `SPermille` have private fields. `new` clamps; `TryFrom` and serde deserialization **reject** out-of-range values with `OutOfRange` (saves and packs are untrusted input, CLAUDE.md), rather than clamping silently.
  - `Money(pub i64)` and `PersonId(pub u64)` keep public fields; all `Money` arithmetic (including `+`, `-`, unary `-`) saturates.
  - `SimTime` gets only `saturating_add(ticks)` and `saturating_since(earlier)`; no duration type is introduced yet.
- **Consequences**: Months are not a duration unit (their length varies by pack). Compound durations can be added later without breaking this grammar. The pack loader (M1.3) must pass the calendar's `days_per_year`.

## ADR-015: RNG streams in `ie-types` (M1.1 slice 3)
- **Context**: `03-simulation-core.md` §5 defines `Purpose` and `stream()` using `blake3` and `ChaCha8Rng`, but `01-architecture.md` §2 lists `ie-types` dependencies as "serde, rand_chacha, libm, smallvec" (no `blake3`).
- **Decision**: `ie_types::rng::stream` is implemented exactly as §5 describes (key = seed, purpose, entity, salt as little-endian `u64`s; ChaCha8 seed = BLAKE3 of the key), so `ie-types` depends on `blake3` and `rand_chacha` (0.10; its `rand_core` 0.10 trait `Rng` provides `next_u64`). `ie_types::rng` re-exports `ChaCha8Rng` and `Rng` so callers use the same versions. `Purpose` is `#[repr(u64)]` with explicit values 1..=10, append-only, exposed through `as_u64()`. It is not `#[non_exhaustive]`, so matches stay exhaustive in the sim.
- **Guards**: a frozen-values test for `Purpose`, and three golden vectors (first 8 `u64` draws) that were computed by an independent Python implementation (BLAKE3 + from-scratch ChaCha8), not by the crate. They must pass unchanged on every Tier 1 OS and CPU; a change breaks every saved world.
- **Consequences**: `docs/01` §2 should list `blake3` for `ie-types` (updated). Any upgrade of `rand_chacha` or `blake3` must keep the golden vectors passing, or go through a new ADR.

## ADR-016: File names, OS paths and CI (M1.1 slice 4)
- **Context**: docs/16 §5 specifies `sanitize_filename()` and per-OS directories; docs/12 §5 and docs/16 §8 specify CI. `directories` (named in docs/02) depends on `dirs-sys` -> `option-ext`, which is MPL-2.0 and not in the license allow-list.
- **Decision**:
  - `ie_types::sanitize_filename` follows docs/16 §5 (NFC, `_` for `< > : " / \ | ? *` and control characters, strip trailing dots/spaces, Windows reserved names, 80 characters on a grapheme boundary, `unnamed` if empty). Reserved names get a `_` prefix. Additions beyond the doc: a 200-byte cap (80 emoji would exceed the 255-byte file-name limit), and `CONIN$`, `CONOUT$` and the superscript digits (`COM¹`...) are reserved too. It sanitizes a stem; `unique_filename(stem, ext, exists)` adds the extension and a `-N` collision suffix counted inside the 80-character limit. IO stays with the caller (the `exists` closure).
  - `ie_types::paths::ie_paths(cli_home)` resolves `--home`, then `IE_HOME`, then the docs/16 §5 OS table (`directories`; macOS logs under `~/Library/Logs`, Linux logs under the XDG state dir). Under an explicit home the layout is `<home>/{data,config,logs}`. `ie-sim` bans these functions in `clippy.toml`.
  - `option-ext` (MPL-2.0, used unmodified) is allowed by a `cargo-deny` exception for that one crate. MPL-2.0 is not in the global allow-list.
  - CI (`.github/workflows/ci.yml`): fmt + clippy once on Ubuntu; tests with `cargo nextest --release` on `windows-latest`, `ubuntu-latest`, `macos-latest` (arm64) and `macos-26-intel`; `check-layering`; `cargo deny`. Tool versions and action tags are pinned. Pack validation, `cargo doc` and the cross-OS save job (docs/12 §5 items 3, 6, 7) wait for the code they exercise (M1.3, M1.5).
- **Consequences**: `docs/01` §2 lists the new `ie-types` dependencies. The first push is the first time the golden RNG vectors and path layouts run on Windows, Linux and Intel macOS.

## ADR-017: MVP1 design deviations (M1.2 to M1.6)

- **Status**: accepted (owner asked for MVP1 in one go; deviations are the simplest thing that meets the milestone gates).
- **Decisions**:
  - Persons live in `BTreeMap<PersonId, Person>`, not `hecs`. Iteration order is the id order, which is deterministic. The ECS can come back when systems need component queries (MVP2).
  - The world starts at `setup.start_year` (hamlet: year 51), so founders can be born at non-negative times.
  - Death times are sampled once from the Gompertz-Makeham hazard (inverse transform, 64-step bisection, `libm` only) and scheduled as one `HealthCheck`; nothing polls per tick.
  - Courtship and conception events carry a "due" time on the person; an event whose time no longer matches is stale and ignored. This stands in for cancellation tokens.
  - Population is held near `carrying_capacity` by scaling conception probability, not by a separate cull.
  - Kinship is the recursive kinship coefficient on the younger id, fixed-point (65536 = 1.0), depth from the pack; marriages above `taboo_kinship` are refused.
  - Hamlet overrides mortality, fertility and `ideal_family_size` in its own `lifecycle.toml` to land in the docs/05 §7 bands.
  - `ie-protocol` carries ids only; `TextBundle` (built by `ie-cli` from the pack) carries all display text, including `days_per_year` so the TUI can date events.
  - The TUI search is client-side over the `People` view (`include_dead` while a filter is active).
  - Persistence: `world.iesave` is the latest snapshot (header + zstd(postcard)); `world.db` holds `events`, `event_participants` and the command `commands` journal, written by a batching thread. On load the database is trimmed to the snapshot (events with `id >= next_event`, commands after `now`). No separate `persons_hist` table yet: dead persons are compact records inside the snapshot (about 160 KB at 300 years, 14 MB resident), so compaction is deferred until it matters.
  - `ie replay --verify` rebuilds the world from the seed and compares the state hash; it is exact because MVP1 commands never change world state.
- **Consequences**: golden hashes `hamlet_seed{1,2}_50y.hash` and `hamlet_seed1_y60.iesave` are the first ones. The hamlet pack changed once after they were first generated (founders are now dealt into mixed-sex households so households do not collapse), which is why hashes were regenerated before the first commit of the fixture.

## ADR-018: MVP2 design deviations (M2.1 to M2.8)

- **Status**: accepted (owner asked for all of MVP2 in one go; the Hamlet pack was removed and Napoleon is the only reference pack).
- **Decisions**:
  - **Needs are lazy**: a need's value is `clamp(base + rate x days since at)`; nothing polls. Only people with a decision loop (stage `can_work` or `can_court`) feel needs with a non-zero rate. Hunger has rate 0 and is set monthly per household from what the household could pay for. Need damage ramps in from `urgent` and applies once a month at or above `critical`.
  - **Utility AI** is as in docs/04 §3 (curves, compensation factor, early-out floor, goal bonus 0.25, weighted pick among options within 85% of the best). A player nudge multiplies the score of the suggested action by 21, so it wins whenever the action is available at all (`requires` still applies). Decisions are made when an action ends; actions last 3 to 10 days, which is what lets 10,000 people run a year in about 4 s.
  - **Expression DSL** (`ie-expr`): hand-written lexer and parser (no parser-combinator crate), fixed-point numbers (x1000), interned words, a typed `Env` trait the simulation implements, an iteration budget on comprehensions. `ie docs builtins` prints the function table from the same data the type checker uses. Units: money, food and budgets are whole units in the DSL (x1000 internally); health, reputation, skill, affinity and need pressure are permille; `age` is whole years.
  - **Economy** is deliberately small: per settlement a food stock, a monthly harvest from a seasonal curve times prosperity times active modifiers (`drought`, `freeze`, `famine`...), a price that follows cover (stock in months), prosperity drift, and a household bill paid richest member first with a charity floor of 0.45 so that poor children are fed. It is a model for stories (famine, riots), not an economics simulation.
  - **Beliefs are not a separate system yet.** Docs/04 §6 describes beliefs about other people; here they are folded into the directed relationship record (`affinity`, `trust`, `familiarity`) plus a 32-entry memory ring per person. A separate belief layer would be needed for intrigue (MVP3). This is a conscious scope reduction.
  - **Storylets**: periodic ones fire from a timer (`months`, else at most a quarter-year apart) with chance `weight x tick / period`; the roll is a hash of (seed, storylet, people, time), compared against the cap `tick / period` before any expression runs. Choices are offered to a possessed party (the host pauses while one is pending) and chosen by utility for everyone else. `ctx_causes` carries `[Storylet, Event]` into effects so a death's cause chain names what led to it.
  - **Director**: a monthly tick; tension decays, a sine wave sets the target, stagnation checks (population growth, wealth Gini, notable events in 5 years) inject tagged storylets, otherwise it steers by the sign of storylet `tension`. Each intervention is an event with a reason.
  - **Cause chains**: `CauseRef` lists on `DomainEvent` and on dead persons' records. Every death gets at least a natural cause (`Aging` or `Misfortune`), then up to four recent causes of the person; every partnership records how it came about.
  - **`roll(seed, purpose, entity, salt)`** in `ie-types::rng` is a SplitMix64 hash for bulk Bernoulli rolls (storylets); anything needing a sequence still uses `stream(...)`.
  - **Possession and replay**: `Watch`, `Unwatch`, `Possess`, `ChooseStoryletOption` and `Nudge` change world state, so they are journaled with their sim time and `ie replay --verify` re-applies them at those times.
  - **Tales v0** (`ie-tales`): reads `world.db` read-only, detects six arc kinds (romance and loss, feud, dynasty, exile and return, disaster, career), ranks them (importance x reach plus a persistence term), keeps at most two per kind per 50-year era, and writes Markdown in English or Indonesian. Every prose line ends in `<!-- ev:ids -->`; `unsourced_lines` is the test that nothing is invented. Not done from docs/15: era detection by change points (fixed 50-year eras), player report, impact score, counterfactual baselines, PDF.
  - **Indonesian**: `--lang id` merges `text/id.toml` over the English table; keys missing there fall back to English.
  - **Performance** (measured, release, Apple silicon, this machine): 10,000 living people, 4.2 s per simulated year (`tests/perf.rs`, ignored by default). Linear scaling from smaller worlds does not hold (cache misses in the `BTreeMap` of persons), so treat the number as measured, not extrapolated.
- **Consequences**: golden hashes `napoleon_seed{1,2}_50y.hash` and `napoleon_seed1_y60.iesave` were regenerated by the MVP2 systems. The demography bands of docs/05 §7 were re-tuned for them.

## Open questions

| # | Question | Default until decided |
|---|---|---|
| Q1 | Player role per pack: observer, god, possessed person, institution? Which in hamlet? | Hamlet: observer + possess + limited nudges |
| Q2 | Should possessing a person auto-pause on their decisions? | Only for storylet choices, configurable |
| Q3 | Same-sex partnerships, adoption, polygamy: on by default in `base`? | Pack options; hamlet decides |
| Q4 | Settlement count for MVP3: one large or several small? | 3 small settlements + migration |
| Q5 | Cross-architecture determinism (ARM) required? | **Resolved**: yes for all Tier 1 platforms (ADR-012) |
| Q6 | License (MIT/Apache-2.0 dual, or proprietary)? | **Resolved**: MIT (owner's decision, see `LICENSE`) |
| Q7 | Language files: ship English + Bahasa Indonesia from MVP1? | English MVP1, Indonesian MVP2 |
| Q8 | Disease as explicit system or storylets only? | Storylets + mortality modifiers until MVP3 |
| Q9 | One player report with a chapter per protagonist, or a separate report per protagonist? | One report, chapters (15 §2) |
| Q10 | Counterfactual baselines: default count and when to run? | 5 runs, on for final reports, off for provisional (15 §6.3) |
| Q11 | PDF engine: Typst library, Typst CLI, or `genpdf`? | Typst library behind a `PdfBackend` trait; decide at M3.8 |
| Q12 | Durations are `SimTime` in docs/07 §Edge and `SimDuration` in docs/09 (`StepFor`), while ADR-014 parses to plain `u64` ticks. Introduce a `SimDuration` newtype? | Plain `u64` ticks until the scheduler (M1.2) or protocol (M1.4) needs one |
