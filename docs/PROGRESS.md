# Progress

Current milestone: **MVP1 built (M1.1 to M1.6), awaiting owner playtest and the first green CI run of the new crates**. Next milestone: M2.1 (not started). See ADR-017 for the deviations taken to get here.

| # | Slice | Status |
|---|---|---|
| 1 | Workspace skeleton, lints, xtask, layering check | done (pending merge to main) |
| 2 | `ie-types`: `SimTime`, duration parsing, `Permille`/`SPermille`/`Money`, `PersonId` | done (develop) |
| 3 | `ie-types`: RNG streams and `Purpose` | done (develop) |
| 4 | `sanitize_filename`, per-OS paths, CI workflow (3 OSes) | done (develop); cross-OS runs unverified until first push |

## Notes

- Branching: work happens on `develop`; `main` receives merges once CI exists (slice 4).
- Toolchain pinned to Rust 1.100.1 (`rust-toolchain.toml`). Dev tools: cargo-nextest 0.9.152, cargo-deny 0.22.3.
- Deferred from `docs/16` §9: `cargo xtask ci` does not yet validate packs (no packs until M1.3) or run `cargo deny` (becomes a CI job in slice 4).
- Slice 2 added `serde` (runtime) and `proptest`, `serde_json` (dev) to `ie-types`; see ADR-014.
- Slice 3 added `blake3` and `rand_chacha` to `ie-types`; golden RNG vectors were cross-checked against an independent Python implementation (ADR-015).
- Slice 4 ships the CI workflow; its first run on the 4 runners is the first real cross-platform proof of the RNG golden vectors and path layouts. Review that run before starting M1.2.
- Slice 4 added `directories`, `unicode-normalization`, `unicode-segmentation` to `ie-types` and a `cargo-deny` exception for `option-ext` (MPL-2.0); see ADR-016.

## MVP1 milestones

| Milestone | Status |
|---|---|
| M1.1 Workspace and foundations | done, CI green on all 4 runners |
| M1.2 Scheduler and clock | done (`ie-sim::scheduler`, `ie-types::Calendar`, `ie-host::WallBudget`) |
| M1.3 Content loading v0 and lifecycle | done: 20/20 seeds in the docs/05 §7 bands; invariants pass every year |
| M1.4 Host and terminal UI v1 | done; pause latency under 50 ms tested; FPS and Windows Terminal unverified |
| M1.5 Persistence and replay | done: save/load/replay verified here; cross-OS runs pending CI; 300-year RSS about 14 MB |
| M1.6 Headless tooling and polish | done except fuzz targets (see notes) |

## MVP1 notes

- Run it: `cargo run --release -p ie-cli -- play --pack packs/hamlet --seed 42`. Keys: Space pause, 1-5 speed, `.` step a day, `/` search, `Enter` family tree, `q` quit (asks to save), `?` help.
- Headless: `ie headless --seed 42 --years 300 --check-invariants --report out/run42.csv --save-dir out/save42`, then `ie replay --save out/save42 --verify` and `ie inspect --save out/save42 --person 1`.
- Not done from the roadmap: fuzz targets for TOML loading and snapshot loading (needs nightly `cargo-fuzz`; the loaders have proptest coverage for arbitrary bytes instead), `ie golden --update` (use `IE_UPDATE_GOLDEN=1`), `StepToNextNotable`, event-log filters in the TUI, a separate `persons_hist` table.
