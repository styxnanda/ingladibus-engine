# Progress

Current milestone: **M1.1 Workspace and foundations** (see `docs/14-roadmap.md`).

| # | Slice | Status |
|---|---|---|
| 1 | Workspace skeleton, lints, xtask, layering check | done (pending merge to main) |
| 2 | `ie-types`: `SimTime`, duration parsing, `Permille`/`SPermille`/`Money`, `PersonId` | done (develop) |
| 3 | `ie-types`: RNG streams and `Purpose` | done (develop) |
| 4 | `sanitize_filename`, per-OS paths, CI workflow (3 OSes) | **next** |

## Notes

- Branching: work happens on `develop`; `main` receives merges once CI exists (slice 4).
- Toolchain pinned to Rust 1.100.1 (`rust-toolchain.toml`). Dev tools: cargo-nextest 0.9.152, cargo-deny 0.22.3.
- Deferred from `docs/16` §9: `cargo xtask ci` does not yet validate packs (no packs until M1.3) or run `cargo deny` (becomes a CI job in slice 4).
- Slice 2 added `serde` (runtime) and `proptest`, `serde_json` (dev) to `ie-types`; see ADR-014.
- Slice 3 added `blake3` and `rand_chacha` to `ie-types`; golden RNG vectors were cross-checked against an independent Python implementation (ADR-015).
- Slice 4 must also run the golden/RNG tests on all 3 OSes (macOS arm64 and x64 included): that is the first real cross-platform proof of the golden vectors.
