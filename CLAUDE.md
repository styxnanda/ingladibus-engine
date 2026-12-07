# Instructions for AI assistants working on Ingladibus Engine (IE)

You are helping build IE, a deterministic life-simulation engine in Rust. The design lives in `docs/`. These rules are binding. If a request conflicts with them, say so and ask before proceeding.

## Before writing code

1. Read `README.md`, then `docs/01-architecture.md` and `docs/03-simulation-core.md`.
2. Find the current milestone in `docs/14-roadmap.md`. Work on **one milestone at a time**. Do not build features from later MVPs "while you're there".
3. Read the doc for the subsystem you are touching (agents → `04`, lifecycle → `05`, etc.).
4. If the design is silent or ambiguous, propose an answer, add it to "Open questions" in `docs/13-decisions.md`, and ask the owner.

## Hard rules (never break these)

### Layering
- `ie-sim` must not depend on `ie-tui`, `ie-host`, `ratatui`, `crossterm`, or any rendering/IO crate.
- `ie-tui` must not have a direct dependency on `ie-sim`. It talks to the simulation only through `ie-protocol` types and the `ie-host` handle.
- `ie-tales` reads the save database read-only and works from `ie-protocol` data. It must not depend on `ie-sim` or `ie-persist`. Report text must come only from recorded events (no invented facts, see `docs/15-tales.md`).
- Verify layering with `cargo xtask check-layering`.
- No display strings inside the simulation. Use IDs and keys (`NameId`, `TextKey`). Text is resolved by clients.

### Determinism (see `docs/03-simulation-core.md` §6)
- No `std::time`, `Instant`, `SystemTime` inside `ie-sim`. Simulation time comes from `SimTime` only.
- No `rand::thread_rng()` or OS entropy inside `ie-sim`. Use `ie_types::rng::stream(seed, purpose, entity)`.
- Never iterate a `HashMap`/`HashSet` where the order affects results. Use `BTreeMap`, `IndexMap` with deterministic insertion, or sort first.
- Transcendental float functions (`exp`, `ln`, `pow`, `sin`) go through the `libm` crate, never `f32::exp` etc.
- Persistent state uses integers / fixed-point (`Permille`, `Money`). `f32` is allowed only for transient scoring.
- Parallel work (rayon) must be read-only over the world. Results are applied sequentially in a sorted order.

### Safety and quality
- No `unsafe` without an ADR in `docs/13-decisions.md`.
- No `unwrap()`/`expect()` in library crates except in tests or with a comment proving it cannot fail.
- Content packs, save files and scripts are **untrusted input**. Validate sizes, depths and references on load. Never panic on bad content; return a typed error.
- Every new system gets: unit tests, an invariant check (if it creates cross-references), and a line in the golden determinism test.

## Workflow

- Keep changes small and compilable. After each change run (PowerShell, owner is on Windows):
  ```powershell
  cargo fmt --all
  cargo clippy --workspace --all-targets -- -D warnings
  cargo nextest run --workspace
  ```
- If a golden determinism hash changes, explain why in the commit message. Unexplained hash changes are bugs.
- When you change a design decision, update the relevant doc in the same change.
- Commit messages: `area: short summary` (e.g. `sim: lazy need evaluation`).

## Naming conventions

- Crates: `ie-<name>`. Modules: snake_case. Types: `PascalCase`. IDs are newtypes: `PersonId(u64)`.
- Content IDs in packs are namespaced strings: `base:hunger`, `napoleon:duelist`.
- Events in the protocol are past tense: `Born`, `Died`, `Partnered`. Commands are imperative: `Pause`, `SetSpeed`.

## Cross-platform rules (see `docs/16-cross-platform.md`)

IE must build, run and produce identical results on Windows, macOS (arm64 and x64) and Linux.

- Natively on floats use only `+ - * /`, comparisons, `abs`, `min`, `max`, `floor`, `ceil`, `round`, `sqrt`. Everything else goes through `libm`. Never `mul_add` or `powi`.
- Never put `usize`/`isize` in persisted or hashed data.
- Never build paths with string concatenation or hard-coded separators; use `std::path` and the `directories` crate. Generated file names go through `sanitize_filename()`.
- Terminal UI: 16 ANSI colors, Unicode box-drawing characters, no Ctrl+S/Ctrl+Q/F-key/Alt/Cmd shortcuts; commands go through the `:` command line.
- Normalize content files (strip BOM, CRLF to LF) before parsing or hashing.
- Project automation is `cargo xtask ...`, not shell scripts.

## Running the project (PowerShell on Windows; bash/zsh equivalents are in `docs/16-cross-platform.md` §9)

```powershell
cargo run -p ie-cli -- play --pack packs/napoleon --seed 42          # terminal UI
cargo run -p ie-cli --release -- headless --pack packs/napoleon --seed 42 --years 300 --report out\run42.csv
cargo run -p ie-cli -- validate --pack packs/napoleon               # content validation
cargo run -p ie-cli -- replay --save saves\world.iesave --to-year 120 --verify
```

## Pacing rules

- At session start, read docs/PROGRESS.md and work only on the slice marked "next".
- Do one slice per session. When its checks pass: update docs/PROGRESS.md, commit,
  summarize, and stop. Never continue into the next slice unprompted.
- If a slice needs more than ~10 files or ~500 lines of new code, stop and propose a split.
- If the docs are ambiguous or contradict each other, ask; record the answer in
  docs/13-decisions.md.
