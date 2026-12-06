# 16 — Cross-platform support (Windows, macOS, Linux)

IE must be buildable, runnable and playable on all three, and **saves and reports must be portable between them**. This doc lists the support matrix, what differs per OS, and the rules that keep it true. These rules are enforced in CI from milestone M1.1, not retrofitted later.

## 1. Support matrix

| Platform | Rust target | Status |
|---|---|---|
| Windows 10/11 x64 | `x86_64-pc-windows-msvc` | Tier 1 (primary dev) |
| macOS 13+ Apple Silicon | `aarch64-apple-darwin` | Tier 1 |
| macOS 13+ Intel | `x86_64-apple-darwin` | Tier 1 |
| Linux x64 (glibc) | `x86_64-unknown-linux-gnu` | Tier 1 |
| Linux arm64 | `aarch64-unknown-linux-gnu` | Tier 2 (built in CI, tests best effort) |
| Windows arm64 | `aarch64-pc-windows-msvc` | Tier 2 |

**Tier 1** means: builds, all tests including golden determinism pass in CI, release binaries are published. **Tier 2**: builds in CI; tests are run when runners are available.

## 2. Build prerequisites

Rust itself is pure cross-platform, but `rusqlite` (feature `bundled`) and `zstd` compile C code, so each OS needs a C toolchain. The first build takes a few minutes while SQLite and zstd compile; later builds are incremental.

**Windows (PowerShell):**
```powershell
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
rustup default stable
```

**macOS (Terminal, zsh):**
```bash
xcode-select --install          # Command Line Tools: clang, make
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

**Linux (Debian/Ubuntu shown):**
```bash
sudo apt install build-essential pkg-config
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Build and run are identical everywhere:

```
cargo build --release
cargo run -p ie-cli --release -- play --pack hamlet --seed 42
```

## 3. Determinism across operating systems and CPUs

Saves, replays, golden hashes and Tales reports must match on every Tier 1 platform, including Apple Silicon (ARM). This **upgrades** an earlier, weaker statement in the docs ("ARM best effort"), because macOS is now ARM-first. Differences to defend against:

| Risk | Rule |
|---|---|
| Float transcendental functions differ per libm | All `exp`, `ln`, `pow`, `sin`, `cos`, `tan`, etc. through the `libm` crate. Also forbid `f32/f64::powi`, `mul_add`, `exp2`, `log2`, `log10`, `cbrt`, `hypot`, `atan2`, `tanh` via `clippy.toml` `disallowed-methods`. Only `+ - * /`, comparisons, `abs`, `min`, `max`, `floor`, `ceil`, `round`, `sqrt` (IEEE-exact) are allowed natively. |
| Fused multiply-add and CPU-specific code | No `-C target-cpu=native` in any profile used for releases or golden tests. No explicit SIMD intrinsics in `ie-sim` unless wrapped and tested on all Tier 1 targets. |
| `usize`/`isize` width | Never in persisted or hashed state. Use `u32`/`u64` explicitly. |
| Endianness / integer encoding | `postcard` and `blake3` are portable; hash canonical byte encodings, not in-memory layouts. |
| Hash map iteration order | Already banned for results (`03` §6); `std`'s `RandomState` differs per process, so any violation would show up as flaky golden tests even on one OS. |
| Locale and Unicode | No locale-dependent functions (`to_lowercase` on IDs, collation). Content IDs are ASCII `[a-z0-9_:-]`. Sort strings by bytes. |
| Directory listing order | Always sort file lists before use. |
| Line endings | The content loader strips a UTF-8 BOM and normalizes CRLF to LF **before** hashing or parsing, so a Windows checkout with `autocrlf` and a Linux checkout produce the same `content_hash`. |
| Git line endings | `.gitattributes`: `* text=auto eol=lf`, and `*.toml text eol=lf`, `*.hash text eol=lf`, so goldens and packs are byte-identical across platforms. |

CI proves it: golden tests run on all Tier 1 runners, and a **cross-OS job** creates a save on one runner, uploads it as an artifact, and verifies `state_hash` after loading on the others (`12-testing-and-tooling.md`).

## 4. Terminal compatibility

| Terminal | Notes |
|---|---|
| Windows Terminal | Best on Windows. Full Unicode and truecolor. |
| conhost (classic console) | Works on Windows 10+ with VT enabled (crossterm does this). Limited fonts. |
| macOS Terminal.app | 256 colors, **no truecolor**; some key combos swallowed. |
| iTerm2, kitty, Alacritty, WezTerm | Full-featured. |
| GNOME Terminal, Konsole, xterm | Fine. |
| tmux / SSH | Works; avoid relying on mouse or exotic keys. |

Rules for `ie-tui`:

- **Baseline is 16 ANSI colors** (the DOS palette). No truecolor requirement, so Terminal.app looks right. Truecolor only as an optional enhancement.
- **Unicode box-drawing characters (U+2500 block)**, not CP437 bytes. They exist in every modern monospace font. A `--ascii` flag (and auto-detect via `NO_COLOR`/`TERM=dumb`) falls back to `+ - |` borders and plain letters.
- Avoid emoji and characters of ambiguous or wide width; width differences break layouts across terminals.
- **Keys**: letters, digits, Enter, Esc, Tab, arrows, PgUp/PgDn. Do **not** rely on Ctrl+S/Ctrl+Q/Ctrl+Z (flow control and job control), F-keys (captured by macOS and some desktops), Alt or Cmd combos. Anything else goes through the `:` command line (`:save`, `:quit`, `:branch`, `:tales`).
- Minimum size 80x25; if smaller, show a friendly "please enlarge your terminal" screen and keep the simulation paused or running without drawing. Handle resize events.
- Fonts are optional: a DOS-style font (such as the Ultimate Oldschool PC Font Pack) is a nice touch on any OS, configured in each terminal's own profile settings, not by IE.
- Restore the terminal on panic and on Ctrl+C on every OS (panic hook + signal handler).

## 5. Paths, files and names

- Use the `directories` crate (`ProjectDirs::from("", "", "Ingladibus")`). Defaults:

| Purpose | Windows | macOS | Linux |
|---|---|---|---|
| Saves, user packs, reports | `%LOCALAPPDATA%\Ingladibus\data` | `~/Library/Application Support/Ingladibus` | `$XDG_DATA_HOME/ingladibus` (`~/.local/share/ingladibus`) |
| Config | `%APPDATA%\Ingladibus\config` | `~/Library/Application Support/Ingladibus` | `$XDG_CONFIG_HOME/ingladibus` |
| Logs | `%LOCALAPPDATA%\Ingladibus\logs` | `~/Library/Logs/Ingladibus` | `$XDG_STATE_HOME/ingladibus` |

- `--home <dir>` (or `IE_HOME`) overrides everything for portable installs.
- **Saves live in a local, non-synced directory** (`LOCALAPPDATA`, not the roaming `APPDATA`). SQLite in WAL mode can corrupt on network shares and cloud-sync folders (OneDrive, iCloud Drive, Dropbox), so the game warns if the save path looks like one.
- **Pack IDs and pack file names**: ASCII `[a-z0-9_-]`, at most 64 characters, unique **case-insensitively** (macOS and Windows file systems are case-insensitive by default). Text *inside* packs is full Unicode (UTF-8, NFC).
- **Generated file names** (world names, character names, reports) go through one `sanitize_filename()` function: replace `< > : " / \ | ? *` and control characters; NFC-normalize (macOS stores names decomposed); strip trailing dots and spaces; avoid Windows reserved names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, with or without extension); truncate to 80 characters on a grapheme boundary; add a numeric suffix on collision. Property-tested in `ie-types`.
- Keep total path lengths under about 200 characters to stay clear of the Windows 260-character limit.

## 6. Packs shipped with the binary

`base` and `hamlet` are **embedded** in the executable (with `include_dir` or `rust-embed`), so a downloaded `ie` runs immediately with no install step. User packs are loaded from `<data>/packs/`. A pack with the same ID in the user directory overrides the embedded one only with an explicit flag, to avoid surprises.

## 7. Timing and threads

- Use monotonic deadlines (`Instant`), not accumulated `sleep(33ms)`; Windows timer granularity (about 15 ms by default) and macOS timer coalescing both make naive sleeps drift.
- The sim thread must not spin while paused (blocking `recv_timeout`), which also avoids battery drain on laptops.
- rayon thread count defaults to physical cores minus one; `--threads N` overrides. Results must be identical for any thread count (golden test).

## 8. CI and releases

GitHub Actions matrix: `windows-latest`, `ubuntu-latest`, `macos-latest` (arm64) and an Intel macOS runner. Each runs fmt/clippy (once), tests in release mode, golden tests and pack validation. Release workflow builds Tier 1 targets and publishes:

```
ie-x86_64-pc-windows-msvc.zip
ie-aarch64-apple-darwin.tar.gz
ie-x86_64-apple-darwin.tar.gz
ie-x86_64-unknown-linux-gnu.tar.gz
```

Unsigned binaries trigger Windows SmartScreen and macOS Gatekeeper warnings when downloaded. Code signing and notarization are deferred until public distribution; building from source is unaffected (`cargo install --path crates/ie-cli`).

## 9. One set of dev commands: `xtask`

Shell scripts differ per OS, so project automation is a Rust crate (`xtask`, the standard `cargo xtask` pattern) that behaves identically everywhere:

| Command | Does |
|---|---|
| `cargo xtask ci` | fmt check, clippy, tests, layering check, pack validation |
| `cargo xtask check-layering` | Reads `cargo metadata` and fails on forbidden direct dependencies |
| `cargo xtask golden [--update]` | Runs or refreshes golden hashes |
| `cargo xtask schema` | Regenerates JSON Schemas for pack editors |
| `cargo xtask release` | Builds release artifacts for the host target |

Equivalent day-to-day commands:

| Task | PowerShell (Windows) | bash/zsh (macOS, Linux) |
|---|---|---|
| Run the game | `cargo run -p ie-cli --release -- play --pack hamlet --seed 42` | same |
| Headless report | `cargo run -p ie-cli --release -- headless --pack hamlet --seed 42 --years 300 --report out\run42.csv` | `... --report out/run42.csv` |
| Find a symbol | `Select-String -Path crates\*\src\*.rs -Pattern "advance"` | `grep -rn "advance" crates/*/src` |
| List crates | `Get-ChildItem crates -Directory` | `ls crates` |

## 10. Manual release checklist (per Tier 1 OS)

1. Launch in the platform's default terminal and one alternative; check box characters, colors, resize.
2. Pause latency under 50 ms at Max speed.
3. Save on this OS, load a save made on another OS, verify hash.
4. Generate both Tales reports (Markdown and PDF) and open them.
5. Create a world with a name containing awkward characters (`Tabudram: "Dunes" / Ø?`) and confirm the report file names are valid.
6. Confirm quitting by Ctrl+C and by closing the window leaves the terminal usable.

## 11. Future graphics clients

Bevy, Godot and Unity all target Windows, macOS and Linux, and clients only consume `ie-protocol`, so nothing here blocks them. Graphics clients bring their own platform concerns (GPU APIs, packaging, signing), which will be documented when that work starts.
