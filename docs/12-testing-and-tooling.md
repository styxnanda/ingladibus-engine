# 12 — Testing, debugging tools and CI

## 1. Test layers

| Layer | Tool | What |
|---|---|---|
| Unit | `#[test]`, nextest | Pure functions: curves, need math, calendar, genetics expression, DSL ops |
| Property | `proptest` | Scheduler ordering (any insertion order → same pop order), genome inheritance bounds, need value monotonicity, money saturation, snapshot round-trip |
| Snapshot | `insta` | Validator error messages, view outputs for a fixed world, chronicle text rendering |
| Golden determinism | custom | Fixed seeds/packs/years → stored state hashes (§3) |
| Demography / dynamics | custom, headless | Statistical bands (05 §7, 06 §8) over many seeds |
| Soak | headless, nightly | 500–1,000 sim years, invariants every 10 years, memory growth check |
| Fuzz | `cargo-fuzz` | Content parser, DSL parse+eval, snapshot loader, command decoder |
| Benchmarks | `criterion`, `ie bench` | Hot paths and macro throughput (11 §1) |

## 2. Invariant checker (`ie-sim/src/invariants.rs`)

Runs in debug builds after every `advance`, and in release every N sim years when `--check-invariants` is set. Returns a list of violations (never panics in release).

Invariants (extend as systems are added):
- Every living `PersonId` maps to exactly one entity, and vice versa.
- Parents are born before children; mother's age at birth within pack fertility range.
- Partnership is symmetric (A.partner = B ⇔ B.partner = A) unless the pack allows polygamy, then set-symmetric.
- Every person is in exactly one location; location occupant indexes match.
- Household membership consistent both ways; no household without members (or it is dissolved).
- No scheduled event refers to a dead person with a current generation (stale is fine).
- Needs, traits, strategy values within 0..=1000.
- Money conservation for closed transactions (sum of transfers = 0, except explicit sources/sinks which are tagged).
- Scheduler: no event time < now.
- Culture aggregates match a full recompute within tolerance (checked yearly).

## 3. Golden determinism tests

```
tests/golden/
  hamlet_seed1_50y.hash
  hamlet_seed2_50y.hash
  hamlet_seed1_50y_with_commands.hash   # uses tests/golden/commands_1.toml journal
```

- Test runs the sim headless and compares `state_hash()` at years 10, 25, 50.
- CI runs the same tests on Windows, Linux and macOS (arm64 and x64) runners; all must match the stored hash.
- Also tested: run once straight through; run again with save/load every 7 years; run again with rayon limited to 1 thread. All three hashes must be equal.
- Updating hashes: `ie golden --update` (requires a commit message explaining the behavior change).

## 4. Debug tooling (build early, it pays back immediately)

| Tool | Milestone | Description |
|---|---|---|
| `ie headless --report run.csv` | M1.6 | Yearly stats: population, births, deaths, mean age, life expectancy, generations, wealth gini, culture means |
| Person inspector in TUI | M1.4 | Every component of a person, raw values |
| "Why?" panel | M2.5 | Decision traces (04 §5) |
| Event log filters | M1.4 | By person, type, importance |
| `ie inspect --save X --person 1234` | M1.6 | Dump a person (living or historical) as TOML |
| `ie trace --save X --person 1234 --from Y80 --to Y81` | M2.6 | Replay with traces enabled for one person |
| `ie sweep` | M3.3 | Parameter sweeps over seeds → CSV for tuning |
| Tracy integration | M2.7 | `--features tracy` for frame/zone profiling |

## 5. CI pipeline (GitHub Actions)

Jobs, on every push/PR:
1. `fmt` — `cargo fmt --all --check`
2. `clippy` — `cargo clippy --workspace --all-targets -- -D warnings`
3. `test` (matrix: `windows-latest`, `ubuntu-latest`, `macos-latest` (arm64), plus an Intel macOS runner) — `cargo nextest run --workspace --release` (release so golden + demography tests are fast). A **cross-OS job** creates a save on one runner, uploads it as an artifact, and the other runners load it and verify `state_hash`; Tales Markdown output must also be byte-identical across runners.
4. `layering` — `cargo xtask check-layering`: fails on a forbidden **direct** dependency (`ie-tui` or `ie-protocol` on `ie-sim`; `ie-tales` on `ie-sim` or `ie-persist`)
5. `deny` — `cargo deny check`
6. `validate-packs` — `ie validate` for every pack
7. `docs` — `cargo doc --no-deps` with `-D rustdoc::broken_intra_doc_links`

Nightly:
- Soak test (1,000 years hamlet), demography bands over 50 seeds, fuzzing 10 minutes per target, benchmarks with regression alert (> 10% slower).

## 6. Debugging a determinism break (procedure)

1. Run the golden test with `--hash-every 1d` to find the first sim day where hashes differ between the two runs (binary search between snapshots).
2. Dump both worlds at that day (`ie inspect --dump-world`) and diff the TOML.
3. Typical causes: `HashMap` iteration, missing RNG salt, parallel phase writing, float transcendental not via `libm`, content load order, a command applied mid-timestamp.
