# Progress

Current milestone: **MVP1 in progress (owner asked to build M1.2 to M1.6 in one go)**. M1.1 Workspace and foundations (see `docs/14-roadmap.md`): all four slices are done locally. Acceptance still needs the first green CI run on all 4 runners. Next milestone: M1.2 (not started).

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
- Before removing `unused_dependencies = "allow"` in `Cargo.toml` (end of M1.1), `ie-content`, `ie-sim`, `ie-host`, `ie-tui` and `ie-cli` still declare dependencies they do not use yet.
- Slice 4 added `directories`, `unicode-normalization`, `unicode-segmentation` to `ie-types` and a `cargo-deny` exception for `option-ext` (MPL-2.0); see ADR-016.

## MVP1 milestones

| Milestone | Status |
|---|---|
| M1.1 Workspace and foundations | done, CI green on all 4 runners |
| M1.2 Scheduler and clock | done (`ie-sim::scheduler`, `ie-types::Calendar`, `ie-host::WallBudget`) |
| M1.3 Content loading v0 and lifecycle | pending |
| M1.4 Host and terminal UI v1 | pending |
| M1.5 Persistence and replay | pending |
| M1.6 Headless tooling and polish | pending |
