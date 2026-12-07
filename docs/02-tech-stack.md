# 02 — Technology stack

Pin exact versions in `[workspace.dependencies]` when the project starts (use the latest stable release of each at that time). Re-evaluate a crate only through an ADR.

## 1. Toolchain

| Item | Choice | Notes |
|---|---|---|
| Language | Rust, stable channel | Pin in `rust-toolchain.toml` (e.g. `channel = "1.xx"`, components `rustfmt`, `clippy`). |
| Edition | 2024 | |
| Targets | Tier 1: `x86_64-pc-windows-msvc` (primary dev), `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu` | Determinism verified on all four in CI. See `16-cross-platform.md`. |
| Test runner | `cargo-nextest` | Faster, better output. |
| Lints | clippy `-D warnings`, `clippy.toml` per crate | See 01 §3. |
| Dependency audit | `cargo-deny` | Licenses, advisories (RustSec), duplicate versions. |
| Coverage | `cargo-llvm-cov` | |
| Fuzzing | `cargo-fuzz` (nightly) | If Windows gives trouble, run fuzzing under WSL2. |
| Profiling | `samply`, Tracy via `tracing-tracy`, Windows Performance Analyzer | |

Workspace `Cargo.toml` essentials:

```toml
[workspace]
resolver = "3"
members = ["crates/*"]

[workspace.lints.rust]
unsafe_code = "deny"
missing_debug_implementations = "warn"

[workspace.lints.clippy]
unwrap_used = "warn"
expect_used = "warn"
float_cmp = "warn"

[profile.release]
lto = "thin"
codegen-units = 1
debug = "line-tables-only"   # usable profiles without full debuginfo

[profile.dev.package."*"]
opt-level = 2                # dependencies fast even in debug builds
```

## 2. Crates by purpose

### Core data and determinism (`ie-types`, `ie-sim`)
| Crate | Use |
|---|---|
| `hecs` | ECS storage for living persons and other entities. Lightweight, archetype-based, no scheduler imposed (we have our own event scheduler). See ADR-004. |
| `slotmap` | Generational keys for non-ECS arenas (locations, households, factions). |
| `smallvec` | Small inline lists (children, needs, tags) without heap allocation. |
| `indexmap` | Insertion-ordered maps when iteration order matters. |
| `rustc-hash` | `FxHashMap` for lookup-only maps (never iterated for results). |
| `rand`, `rand_chacha` | `ChaCha8Rng` as the deterministic RNG; `rand_distr` for normal/Poisson/etc. |
| `libm` | Platform-consistent `exp`, `log`, `pow`, `sin`. |
| `fixed` *(optional)* | Fixed-point types if `Permille`/integer money turn out insufficient. Start without it. |
| `bitflags` | Flag sets (relationship kinds, person flags). |
| `lasso` | String interning for names and content IDs (`Spur` → `NameId`). |
| `blake3` | State hashing for golden tests and replay verification. |

### Content (`ie-content`, `ie-script`)
| Crate | Use |
|---|---|
| `serde`, `toml` | Pack files are TOML (human-friendly, diff-friendly). |
| `schemars`, `serde_json` | Generate JSON Schemas from Rust def types; editors (VS Code "Even Better TOML") use them for autocomplete and validation. |
| `winnow` | Parser for the condition/effect expression DSL. |
| `rhai` | Sandboxed scripting for complex content logic (MVP3). Configure op/depth/string limits. |
| `semver` | Pack and engine version compatibility. |

### Concurrency and host (`ie-host`)
| Crate | Use |
|---|---|
| `crossbeam-channel` | Command and event channels. |
| `arc-swap` | Lock-free publish of the latest `ViewSet`. |
| `rayon` | Data-parallel read-only phases inside the sim. |

### Persistence (`ie-persist`)
| Crate | Use |
|---|---|
| `postcard` | Compact serde binary format for snapshots. Stable, well maintained. |
| `zstd` | Compression for snapshots (centuries of history compress very well). |
| `rusqlite` (feature `bundled`) | Event log, chronicle index, command journal. `bundled` avoids needing SQLite installed on Windows. |

### Terminal client (`ie-tui`)
| Crate | Use |
|---|---|
| `ratatui` | Widgets, layout, rendering. |
| `crossterm` | Cross-platform terminal backend; works in Windows Terminal and PowerShell. |
| `tui-tree-widget` *(optional)* | Collapsible family tree; or write a custom widget. |

### Platform and reports (`ie-types`, `ie-tales`, `ie-cli`)
| Crate | Use |
|---|---|
| `typst` (library; pin the version, keep it behind a `PdfBackend` trait) | PDF output for Tales. Pure Rust; fallbacks are the `typst` CLI or `genpdf`. See `15-tales.md` §11. |
| `directories` | Per-OS data, config and log directories. |
| `include_dir` | Embed the `base` and `napoleon` packs in the binary. |
| `unicode-normalization`, `unicode-segmentation` | NFC normalization and grapheme-safe truncation in `sanitize_filename()`. |

### CLI, logging, errors
| Crate | Use |
|---|---|
| `clap` (derive) | `ie play | headless | validate | replay | branch | bench`. |
| `tracing`, `tracing-subscriber`, `tracing-appender` | Structured logging to file (never to stdout while the TUI runs). |
| `thiserror`, `anyhow` | Library and binary errors. |

### Testing
| Crate | Use |
|---|---|
| `proptest` | Property tests (genetics, DSL, scheduler ordering). |
| `insta` | Snapshot tests (views, chronicle text, validator messages). |
| `criterion` | Micro-benchmarks (utility scoring, queue ops). |
| `libfuzzer-sys` | Fuzz targets. |

## 3. Developer environment (Windows; macOS and Linux setup is in `16-cross-platform.md` §2)

```powershell
# Install toolchain
winget install Rustlang.Rustup
rustup default stable
rustup component add clippy rustfmt
rustup toolchain install nightly        # only for cargo-fuzz

# Tools
cargo install cargo-nextest cargo-deny cargo-llvm-cov samply

# Terminal: use Windows Terminal with a monospace font that has box-drawing glyphs
# (Cascadia Mono, or a DOS-style font such as "Px437 IBM VGA" from the Ultimate Oldschool PC Font Pack).
```

Editor: VS Code or RustRover with `rust-analyzer`, plus the "Even Better TOML" extension pointed at `schemas/*.json` for pack autocomplete.

## 4. What we deliberately do not use

| Not used | Why |
|---|---|
| `bevy` (full engine) in the core | Couples the core to an engine schedule and plugin model. A Bevy *client* is welcome later. |
| `tokio` / async | Nothing in the core is IO-bound. Threads and channels are simpler and more predictable. |
| `bincode` | Use `postcard` for snapshots (simple, stable format). |
| JSON for packs | Comments and multiline strings matter for authors; TOML has both. |
| Global singletons / `lazy_static` state in sim | Breaks determinism, testing and branching. |
