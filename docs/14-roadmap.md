# 14 — Roadmap: MVP1 → MVP3

Each MVP ends with something runnable and fun to watch. Each milestone is sized for roughly 1–3 weekends of part-time work with AI assistance. Do them in order; acceptance criteria are hard gates.

The end state after MVP3 is **not** "the ultimate engine". It is the point where IE is **distinguishable**: no other engine combines (1) evolving, inherited life strategies, (2) explainable decisions, (3) deterministic branching timelines, (4) proven genre independence, and (5) Tales, an auto-written, impact-measured account of the world and of the player's life, in a lightweight terminal-first package.

---

## MVP1 — "Heartbeat": people are born, live, pair, reproduce and die, forever

**Goal**: A village of 50 founders runs unattended for 300+ years in the terminal with pause and speed control, family trees, and deterministic replay. No real AI yet; people follow simple rules.

### M1.1 Workspace and foundations
- Workspace, crates (`ie-types`, `ie-content`, `ie-sim`, `ie-protocol`, `ie-host`, `ie-tui`, `ie-cli`), lints, `clippy.toml` bans, CI (fmt, clippy, test on Windows, Linux and macOS arm64+x64, `cargo xtask check-layering`), `xtask` crate, `.gitattributes` forcing LF, `directories`-based path handling and `sanitize_filename()` (see `16-cross-platform.md`).
- `ie-types`: `SimTime`, durations parser (`"3d"`), `Permille`, `SPermille`, `Money`, `PersonId`, RNG `stream()`, `Purpose`.
- **Accept**: CI green; property tests for duration parsing and RNG stream independence.

### M1.2 Scheduler and clock
- Event queue with `(time, seq)` ordering, lazy cancellation tokens, `advance(until, budget)`.
- `Budget` trait, `Unlimited` and wall-clock implementations (wall-clock lives in `ie-host`).
- Calendar conversion (base pack, 360-day year).
- **Accept**: proptest: random insertion orders produce identical pop order; cancelled events never dispatch.

### M1.3 Content loading v0 and lifecycle
- Pack manifest, `base` + `hamlet` packs: calendar, stages, mortality (Gompertz–Makeham), fertility curve, genes (≥ 4 genes, ≥ 4 traits), names lists, setup (50 founders, 10 households, 5 locations).
- Systems: birthdays/stages, sampled death times, courtship (simple attraction: age, trait similarity, kinship taboo), conception, pregnancy, birth, genetics (diploid, mutation), death processing with basic inheritance (partible), orphan re-homing.
- Domain events: `Born`, `Died`, `ComingOfAge`, `Partnered`.
- **Accept**: headless 300 years for 20 seeds: demography bands in 05 §7 met in ≥ 16 seeds; invariants pass every year.

### M1.4 Host and terminal UI v1
- Sim thread, command channel, `ArcSwap<ViewSet>`, subscriptions.
- TUI: header clock, speed controls, pause, step day, event log, people list, person card with traits/genes/lineage, family tree (up 2 / down 3), search by name.
- **Accept**: UI ≥ 20 FPS at Max speed; pause responds < 50 ms; terminal restored on panic; works in Windows Terminal.

### M1.5 Persistence and replay
- Snapshots (postcard+zstd with header), SQLite event log + command journal + historical persons, autosave, load, `ie replay --verify`.
- History compaction for dead persons.
- **Accept**: golden hashes equal across: straight run, save/load every 7 years, 1-thread run, Windows vs Linux vs macOS (arm64 and x64), including a cross-OS job that loads a save created on another OS. Memory after 300 years < 200 MB.

### M1.6 Headless tooling and polish
- `ie headless --report`, `ie inspect`, invariant checker flag, `ie validate` with collected errors.
- Fuzz targets for TOML loading and snapshot loading.
- **MVP1 demo**: watch Sukamaju from year 1 to year 300 at x1000, pause, browse a 10-generation family tree, save, quit, reload, continue.

---

## MVP2 — "Minds": people choose how to live, and you can ask them why

**Goal**: People have needs, jobs, relationships, memories and goals, decide with utility AI, and every decision is explainable. Events and a director keep history interesting.

### M2.1 Needs and actions
- Lazy needs with threshold scheduling; action defs; activity component; decision triggers; decision buckets with rayon scoring + sorted application.
- Base actions: rest, eat, work, socialize, court, care_for_child, idle, travel.

### M2.2 Expression DSL v1
- Parser (winnow), type checker, bytecode, builtins table, constant folding; used by action `requires`, considerations, effects. Fuzz targets. `ie docs builtins`.
- Move M1 hard-coded rules (attraction, fertility desire) into DSL-defined pack data.

### M2.3 Space, relationships, households, economy v1
- Location graph with travel times; relationship graph (directed, lazy decay, capacity); households with budgets; roles/jobs; food production and consumption; monthly prices; famine pressure.

### M2.4 Memory, beliefs and goals v1
- Episodic memory ring; beliefs (sparse, capped) used for target selection; 1–3 life goals with HTN-lite methods (own land, raise family, master a craft).

### M2.5 Explainability
- `DecisionTrace` for focus/watched persons; `Explain` view; "Why?" panel in TUI; cause chains on `Died`, `Partnered`, `Separated`.

### M2.6 Storylets, director, chronicle v1
- Storylets (periodic, on_event, pair scope, choices scored by NPC utility), follow-ups, cooldowns. Hamlet: ≥ 30 storylets (harvests, illness, feuds, festivals, elopements, fires, bandits).
- Director with tension curve and stagnation checks.
- Chronicle (importance filter, template text with deterministic `pick`), legend pages, History screen.
- `ie trace` for one person over a time range.

### M2.7 Performance pass and Indonesian text
- Profile and hit MVP2 targets (10,000 living, 1 year < 5 s). Tracy feature flag.
- `text/id.toml` for hamlet (Bahasa Indonesia) alongside English.
### M2.8 Tales v0: the world report
- `event_participants` table; culture and ownership metrics in the yearly `stats` samples; `ie-tales` crate (read-only over `world.db`); era segmentation; importance ranking; `chronicle` style prose in English and Indonesian; Markdown output titled with the world's name; `ie tales --world`.
- **Accept**: a 300-year hamlet run produces a world report with named eras, at least 3 arcs per century, a source event ID behind every sentence, and byte-identical output on Windows, macOS and Linux.

**Accept (MVP2)**: 300-year runs with ≥ 3 distinct notable "stories" per century in the chronicle (feuds, dynastic rises/falls) in ≥ 80% of seeds; every death and partnership has an explainable cause chain; player can possess a person and play their life through storylet choices and nudges.

---

## MVP3 — "Lineages": strategies evolve, timelines branch, any genre works

**Goal**: The four distinguishing features are in place and visible. After MVP3, IE is a unique engine.

### M3.1 Strategy genome and dual inheritance
- Strategy axes (pack), strategy bias in utility, goals and courtship; success metric; vertical transmission at coming of age; yearly review with payoff-biased, conformist and exploratory learning; culture aggregates per household/settlement.
- **Accept**: calibration tests in 06 §8 pass.

### M3.2 Culture and lineage views
- Culture screen with trends; strategy lineage tree; `StrategyRevised` in the chronicle ("Ratna abandoned her parents' frugal ways after watching the merchant Hasan prosper").

### M3.3 Experiment tooling
- `ie sweep` parameter sweeps across seeds to CSV; documented tuning workflow; a few saved "interesting seeds" as regression scenarios.

### M3.4 Timeline branching
- Branch table, fork from snapshot + replay, branch salt ("reroll fate"), branch switcher, basic compare view (population, culture means, "where are they now" for selected persons).
- **Accept**: fork at any past year in < 5 s at hamlet scale; branches share pre-fork history storage.

### M3.5 Multiple settlements, migration, factions, LOD
- 3 settlements generated from templates, travel and migration, outsider arrivals; factions with goals and stances; generic contest system for conflict ("any enemy types" via data); LOD tiers Focus/Active/Dormant with journaled UI-driven LOD.
- **Accept**: 50,000 living persons at 1 sim year < 10 s.

### M3.6 Scripting and two more genre packs
- `ie-script` (Rhai, sandboxed limits, effect buffer API).
- `metro` (modern city: careers, rent, education, dating) and `colony` (sci-fi outpost: scarcity, artificial gestation option, external threats).
- **Accept**: both packs run 200 years with demography/dynamics bands defined for each, with **zero** genre-specific engine code (only generic features/builtins added).

### M3.7 Tales: the player's report and the verdict
- Protagonist segments from the journal; event attribution (`15-tales.md` §6.2); the five Impact Score components; counterfactual baseline runs through branching (`baselines` table, `ie tales --baseline N`); tiers, title families, epithets; archetype classifier; settling period and Provisional/Final stamps; `ConcludeStory` and the TUI "Await history's verdict" flow; player report in Markdown.
- **Accept**: a null baseline yields ≈ 0 deviation; a strong test intervention yields a clear deviation; synthetic scores at each tier boundary give the expected tier and title; the Markdown is byte-identical across Windows, macOS and Linux.

### M3.8 Tales: PDF, charts and novel style
- Document model with Markdown and Typst PDF backends, embedded fonts, SVG charts (population, wealth, culture, fortune graph), cover page and table of contents, `novel` prose style, Bahasa Indonesia grammars, PDF smoke tests on all three OSes.
- **Accept**: both reports render to PDF on Windows, macOS and Linux, and a PDF failure never prevents the Markdown from being written.

### M3.9 1.0-candidate polish
- Help screen, onboarding pack guide (`docs/pack-authoring.md`), schema export, save compatibility policy, crash reporter writing seed + journal to a bundle for reproduction.

**MVP3 demo**: run Sukamaju for 400 years. Watch a merchant culture spread from one family to the whole valley. Open the "Why?" panel on a young man leaving for the city. Branch the timeline at year 210 when the plague hit, reroll fate, and compare the two valleys 100 years later. Then switch to the `colony` pack and see the same engine produce a completely different society. Finally, conclude your protagonist's story, wait out the 50-year verdict, and read the two reports: the world's chronicle, and your own life, titled by the mark you left.

---

## After MVP3 (not planned in detail)
- Graphics client (Bevy first, given the Rust core), `ie-server` out-of-process protocol, spectator/remote terminal.
- Gossip and reputation propagation through beliefs; intrigue.
- Statistical (cohort) LOD tier for whole distant regions; world map with many settlements.
- Technology/innovation system; institutions and laws as evolving culture.
- Optional LLM flavor text for chronicle entries (decoration only, never decisions).
