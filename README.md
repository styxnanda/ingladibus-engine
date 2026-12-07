<div align="center">

# Ingladibus Engine

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Status: pre-alpha](https://img.shields.io/badge/status-pre--alpha-orange.svg)
![Rust 1.100.1](https://img.shields.io/badge/rust-1.100.1-informational.svg)

[⭐ Star the project](https://github.com/styxnanda/ingladibus-engine)

</div>

---

Ingladibus Engine is a genre-agnostic game engine for sandbox games at a maximum extent of freedom. It's designed to build a game that is free and open, leaving space in the imagination. Suited for games that allows you to be anyone in any world and in any time period.

## Status

**Pre-alpha, version 0.0.0. A playable demo exists; everything else is still ahead.**

Ingladibus Engine is built in three stages (MVP1 to MVP3, 23 milestones in all). Version 1.0.0 is the 1.0-candidate polish at the end of the third stage.

| Stage | Milestones | State |
|---|---|---|
| MVP1 | M1.1 to M1.6 | Built: a village of nobles lives, pairs, reproduces and dies for 300+ years in a terminal UI, with save, load and replay. Awaiting playtest. |
| MVP2 | M2.1 to M2.8 | Built: needs, goals, storylets, a drama director, explainable deaths and partnerships, possession, Tales world reports (English and Indonesian). Awaiting playtest. |
| MVP3 | M3.1 to M3.9 | Not started |

Roughly 6 of 23 milestones are built. The detailed plan is in [docs/14-roadmap.md](docs/14-roadmap.md) and the current slice is tracked in [docs/PROGRESS.md](docs/PROGRESS.md).

## Build guide

Ingladibus Engine is written in Rust and builds on Windows, macOS and Linux.

### Prerequisites

1. Install [rustup](https://rustup.rs). The repository pins Rust 1.100.1 in `rust-toolchain.toml`, and rustup installs it for you.
2. Install a C toolchain, which some dependencies need:
   - **Windows:** Visual Studio Build Tools with the C++ workload.
   - **macOS:** `xcode-select --install`
   - **Linux (Debian/Ubuntu):** `sudo apt install build-essential pkg-config`
3. Optional, for the full check suite: `cargo install --locked cargo-nextest cargo-deny`

### Build and test

```bash
git clone git@github.com:styxnanda/ingladibus-engine.git
cd ingladibus-engine
cargo build --workspace
cargo xtask ci
```

`cargo xtask ci` runs the format check, clippy with warnings denied, the tests and the dependency-layering check. It behaves the same on every OS. 
### Try the demo world

```bash
cargo run --release -p ie-cli -- play --pack packs/napoleon --seed 42
```

`Space` pauses, `1` to `5` set the speed, `/` searches, `Enter` opens the family tree, `?` shows help and `q` quits. For a run without a UI: `cargo run --release -p ie-cli -- headless --years 300 --report out/run.csv`.

## Contributing

Contributions are welcome, and by contributing you agree they are licensed under the [MIT License](LICENSE).

1. Read [CLAUDE.md](CLAUDE.md). It holds the project rules: crate layering, determinism and cross-platform requirements.
2. Check [docs/PROGRESS.md](docs/PROGRESS.md) for the slice being worked on, and open an issue before starting anything larger.
3. Branch from `develop`, keep changes small, and make sure `cargo xtask ci` passes before you push.
4. Write commit messages as `area: short summary`, for example `sim: lazy need evaluation`.
5. Open a pull request against `develop`. `main` only receives merges from `develop`.

## AI usage

In the spirit of freedom and sandbox, go wild with AI so we can build this dream engine together. But you're still responsible for the things you spew.

## License

Released under the [MIT License](LICENSE).
