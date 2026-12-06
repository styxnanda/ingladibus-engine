# 15 — Tales: the world report and the player's report

Tales turns a playthrough into readable, measured accounts. It is a signature feature of IE and shares the "explainable and deterministic" spirit of the rest of the engine: every sentence in a report traces back to recorded events, and the same save always produces the same report.

## 1. Outputs

Every playthrough can produce two reports, in Markdown (always) and PDF (when the PDF backend is available):

| Report | Title (H1 / PDF cover) | About |
|---|---|---|
| **World report** | **Always the world's name** (e.g. `Tabudram`), subtitle `A chronicle of Year 1 to Year 412` | The world's chronology: eras, great persons and houses, wars, disasters, cultural shifts, the fate of lineages |
| **Player report** | Protagonist's name and title, with a tier-based documentary title when earned (§3) | The protagonist's life, their impact on the world, their legacy, and what kind of life it was |

- The two reports cross-reference each other. The world report mentions the protagonist's era and deeds; the player report links to world context.
- **When generated**: on demand at any time (`ie tales`, or `:tales` in the TUI), automatically when a story concludes (`ConcludeStory`), when the world goes extinct, and optionally on quit. A report generated before the story has settled is marked **Provisional** (§5.3).
- **World name**: from `setup.toml` (`world_name`), or generated from the pack's naming grammar at creation and stored in `meta`. The player may change it with `SetWorldName`. A branch inherits the parent's name unless renamed.

## 2. Protagonists and stories

- A **protagonist segment** is a span of time during which the player possessed one person. Segments come from the command journal (`Possess` commands, see `10-persistence-and-replay.md`), so no extra bookkeeping is needed.
- A **story** is the connected line of segments for one playthrough branch. The player report's *primary protagonist* is the first possessed person, unless the player chooses another at conclusion. Later protagonists (a widow, an heir) appear as chapters of the same story: "The Heir's Tale".
- `ConcludeStory` marks the story finished (the world continues). If the player simply stops possessing anyone (observer mode), the story concludes when the last protagonist dies.
- Open question Q9 (see `13-decisions.md`): whether each protagonist should get a separate report instead. Default: one report, one chapter per protagonist.

## 3. Titles and tiers

### 3.1 Tier by Impact Score
The **Impact Score** (0..1000, §6) maps to a tier through pack-defined thresholds:

| Tier | Default min score | Title treatment |
|---|---|---|
| 0 Obscure | 0 | Name only |
| 1 Modest | 100 | Name only |
| 2 Notable | 250 | Name only |
| 3 Renowned | 450 | Documentary title |
| 4 Great | 650 | Documentary title |
| 5 Legendary | 800 | Documentary title |
| 6 World-shaping | 920 | Documentary title |

Below Renowned, the report falls back to the character's name (with title), exactly as requested.

### 3.2 Title family by valence and agency
Not every grand life is a triumph. Two measured quantities pick the *family* of title:

- **Valence** (-1000..+1000): average sentiment of how the world remembers the protagonist (beliefs and memories of living people) combined with the sign of their attributed events.
- **Agency**: share of the protagonist's high-importance events where they were the *actor* (as opposed to things that happened *to* them).

| Family | Condition (defaults) | Renowned | Great | Legendary | World-shaping |
|---|---|---|---|---|---|
| **Triumph** (also used for mixed) | valence ≥ -250 | The Tale of {name} | The Great Adventure of {name} | The Legendary Story of {name} | How {name} Changed the World |
| **Tragedy** | valence < -250 and agency < 50% | The Sorrows of {name} | The Tragedy of {name} | The Lament of {name} | How the Fall of {name} Changed the World |
| **Infamy** | valence < -250 and agency ≥ 50% | The Shadow of {name} | The Dark Chronicle of {name} | The Terrible Legend of {name} | How {name} Broke the World |

All of these are `TextKey`s in the pack's language files; packs can replace them, add more families, or add arc-specific overrides (for example an exile-and-return arc could use "The Long Road Home of {name}").

### 3.3 The `{name}` part
`{name}` = honorific/title + given name + family name/house + optional epithet, assembled by pack rules (`[title].format` in `tales.toml`). Examples: `King Aldric of Tabudram`, `Aldric the Oathbreaker`. Pieces that don't exist are omitted. The *highest title ever held* is used. If the pack enables epithets, the epithet comes from the most common reputation tag in living people's beliefs about the protagonist at death.

Examples for a Tabudram-style life: tier Great + Tragedy → **The Tragedy of King Aldric the Coward of Tabudram**; tier Obscure → **Aldric of Tabudram**.

## 4. Data Tales needs

Tales reads the SQLite database (`world.db`) **read-only** and never touches the live simulation. Required data (the schema additions are listed in `10-persistence-and-replay.md`):

| Need | Source |
|---|---|
| All events with participants and roles | `events` + `event_participants` (new) |
| Protagonist segments | `commands` (Possess) |
| Cause chains | `DomainEvent.causes` |
| Historical persons and lineage | `persons_hist` |
| Time series: population, wealth gini, culture axis means, settlement ownership | `stats` (yearly; culture axes and ownership metrics added) |
| Reputation / remembrance samples | `stats` sampled for protagonists and their lineage at death +0/+25/+50 years |
| Counterfactual baselines | `baselines` (new), produced by headless runs (§6.3) |

Low-importance events (`ActionStarted`) are not stored for ordinary people, so reports are built from notable events only. Possessed persons are always in the Focus LOD tier, so their lives are recorded in detail.

## 5. Pipeline

`ie-tales` is a pure function from recorded data to a document: `collect → segment → detect arcs → rank → compose → render`.

### 5.1 Collect and segment
- Build per-person timelines and a world timeline of events with importance.
- **Era segmentation**: find change points in the yearly stats (population, gini, culture means) and mark major events (wars, plagues, dynasty changes, migrations) as boundaries. Minimum era length defaults to 15 years and maximum count is bounded (about one era per 40 years). Each era is named from a pack grammar using its dominant theme tag ("The Age of Famine", "The Long Peace", "The Years of the Three Kings").

### 5.2 Arc detection
Arcs are patterns over events that make a chronology read like a story. Detectors are code, pack-enabled and parameterized in `tales.toml`:

| Arc | Detection |
|---|---|
| Rise and fall | Monotonic climb then collapse in wealth, rank or reputation |
| Feud | Repeated negative relationship events between two persons or lineages |
| Dynasty | A title or land passing down a lineage |
| War | Cluster of conflict events between factions |
| Disaster and recovery | Sharp stat drop followed by regrowth |
| Romance and loss | Partnership events followed by death or separation |
| Exile and return | Leaving a home location/realm, long absence, coming back |
| Betrayal | Event whose cause chain includes a hidden plot by a person the victim trusted (needs the intrigue system) |
| Redemption | Strong negative reputation turning positive |

Each arc records participants, time span, constituent events, valence and magnitude. **Significance** = Σ importance × log(reach) × persistence. Only the top arcs per era make it into the main text; the rest appear in the appendix timeline.

### 5.3 Provisional and final reports
Persistence and remembrance cannot be measured at the moment of death. The **final verdict** is only assigned after a *settling period* (default 50 years) after the last protagonist's death.

- Before then, the report is stamped **Provisional**, with the title chosen from the measurements available so far, and says what is still pending.
- In the TUI, on `ConcludeStory` or death, the player is offered "Await history's verdict": the world runs on in observer mode for the settling period, then the final report is generated.
- `ie tales --final` refuses to finalize before the settling period has passed in the saved world.

### 5.4 Composition (prose)
- **Deterministic and template-driven.** Sentences come from grammars keyed by event kind and arc type, in the pack's language files (`text/en.toml`, `text/id.toml`). Variation uses a stable hash of the event ID (no wall-clock, no ambient randomness), so output is reproducible.
- **Styles**: `chronicle` (terse, dated entries) and `novel` (connected prose with era openings, transitions like "Years later", callbacks to earlier events, foreshadowing from known arcs). Selectable per run.
- **No invented facts.** Every sentence produced carries the IDs of the events it was generated from. In Markdown they appear as invisible comments (`<!-- ev:1234,1240 -->`). A test fails if any sentence has no source facts. The renderer may reorder, summarize and connect, but never add.
- Honest limitation: template prose is more formulaic than an author's. Quality scales with the amount of grammar content a pack ships, which is a good job for AI-assisted writing.
- **Optional LLM narrator** (post-MVP3): takes the structured fact list of one chapter and produces prose. Off by default, clearly labeled in the output, must not add facts, and never influences the simulation. Everything else works fully offline.

## 6. Impact and legacy measurement

This is what makes the player report more than a biography.

### 6.1 Impact Score components (each 0..1)

| Component | Measures | Default weight |
|---|---|---|
| **Reach** | Number of distinct persons and places affected by events attributed to the protagonist (their actions, decisions, commands), log-scaled against peak population | 0.20 |
| **Magnitude** | Share of the world's total event importance during their lifetime that is attributed to them, plus rank of titles held and wars decided | 0.20 |
| **Persistence** | How much outlasts them, measured at death +50y: descendants alive (as a share of population), titles and lands still held by their line, institutions they founded that still exist, share of the population carrying their strategy lineage | 0.20 |
| **Counterfactual** | How much the world differs from worlds where the player never directed them (§6.3), in units of baseline noise | 0.25 |
| **Remembrance** | Fraction of living adults at death +25y holding a belief or memory about the protagonist, plus chronicle mentions after death | 0.15 |

`Impact = round(1000 × Σ weight × component)`. If counterfactual analysis is disabled or unavailable, its weight is redistributed proportionally and the report says so explicitly ("measured without counterfactual analysis"). Tales uses `libm` and integer arithmetic for these computations so tiers are reproducible across platforms.

### 6.2 Attribution
An event is **attributed** to the protagonist if they are an actor of the event or if their actions or commands appear in its cause chain within `attribution_depth` hops (default 3), with weight decaying per hop. This is why `DomainEvent` records participants and causes (`09-protocol-and-clients.md`).

### 6.3 Counterfactual baselines ("the world without your hand")
Because IE is deterministic and supports branching, it can answer: *what would have happened if the player had not steered this person's life?*

1. Fork the timeline at the **start of the first protagonist segment**.
2. Run **N baseline branches** (default 5) forward to the same end time. In each, the protagonist is left to ordinary NPC AI: no `Possess`, no player choices, no nudges. Each baseline uses a different branch salt so the spread of outcomes is measured.
3. At horizons (death +0, +25, +50 years) compare the actual world with the baselines on a set of metrics: population, wealth gini, culture axis means, who holds which titles and lands, lineage shares, number of settlements and conflicts.
4. For each metric compute how far the actual value is from the baseline mean in baseline standard deviations. Component value = clamp(mean deviation / 3, 0, 1).
5. Store results in the `baselines` table so they are computed once.

Why this is meaningful: RNG streams are keyed by `(seed, purpose, entity, salt)` and not drawn from a shared sequence, so a baseline diverges from the actual run *only* where the player's choices causally changed something. That localizes the difference and makes it measurable.

**Honest limitations, stated in the report itself:**
- This measures the effect of the *player's choices*, not of the character's existence.
- Chaotic systems amplify small differences. Comparisons are statistical, so "no measurable difference beyond random variation" is a legitimate and reported result, and a quiet life then scores low on this component by design.
- Baseline runs cost real time (N headless runs of the protagonist's lifespan; at hamlet scale a few seconds to minutes). It is opt-in (`--baseline N`, default on for final reports, off for provisional ones).

### 6.4 Legacy section contents
Descendants (counts by generation, notable ones, how many alive at +50y), titles/lands/institutions retained or lost, strategy lineage spread (maps to `06-culture-and-strategy-evolution.md`), things named for them, how they are remembered (reputation at +0/+25/+50y with the dominant tags), and an honest verdict sentence derived from the numbers.

### 6.5 "What kind of life": archetypes
A pack-defined, rule-based classifier (`tales.toml` `[[archetype]]`) labels the life from game data only: event mix, titles, locations, relationship patterns and how the protagonist's traits and strategy axes changed between birth and death. Examples: *a life of duty*, *a wanderer's life*, *a ruler's life*, *a life in exile*, *a life of quiet devotion*. The report explains which facts led to the label. No psychological inference beyond recorded game state.

## 7. World report structure

1. **Cover**: world name, years covered, seed and pack versions in a small colophon.
2. **Prologue**: starting conditions (settlements, founding houses, environment).
3. **Eras** (one chapter each): summary stats, top arcs, notable births and deaths, wars and disasters, cultural shifts with small charts.
4. **Houses and lineages**: rise and fall of the major lineages, with strategy lineage spread.
5. **Culture**: axis means over time, divergence between settlements, turning points.
6. **The protagonist in the world**: short section on the player's story and links to the player report, including the counterfactual verdict.
7. **Fates**: what became of notable persons and houses.
8. **Epilogue**: state of the world at report time (or extinction).
9. **Appendices**: full timeline table, population and wealth charts, family trees of major houses, glossary, methodology note.

## 8. Player report structure

1. **Cover**: title per §3, one-line epitaph (from the dominant arc), tier badge and Provisional/Final stamp.
2. **Prologue**: birth, family, circumstances, the world they entered.
3. **Chapters by life stage and arc**: childhood, youth, adulthood, power, decline, death. Each includes turning points chosen by importance × agency.
4. **People who mattered**: top relationships by affinity and event involvement.
5. **Character arc**: traits and strategy axes at birth vs. at death, with a short table or chart and the events that moved them.
6. **Fortune graph**: wealth, rank and reputation over the life.
7. **Death**: circumstances and cause chain.
8. **Impact**: component-by-component scores, baseline comparison with the variance caveat, and plain-language verdict.
9. **Legacy** (§6.4) and **What kind of life** (§6.5).
10. **Later protagonists**: chapters for heirs or partners the player continued as.
11. **Verdict**: tier, title family and why that title was chosen.
12. **Appendix**: timeline of the protagonist, descendants tree, method notes.

## 9. Pack configuration (`tales.toml`)

```toml
[tales]
languages = ["en", "id"]
default_style = "novel"           # chronicle | novel
settling_period = "50y"
baseline_runs = 5
baseline_horizons = ["0y", "25y", "50y"]
attribution_depth = 3
era_min_length = "15y"

[weights]
reach = 0.20
magnitude = 0.20
persistence = 0.20
counterfactual = 0.25
remembrance = 0.15

[[tier]]  id = "obscure"       min = 0
[[tier]]  id = "modest"        min = 100
[[tier]]  id = "notable"       min = 250
[[tier]]  id = "renowned"      min = 450
[[tier]]  id = "great"         min = 650
[[tier]]  id = "legendary"     min = 800
[[tier]]  id = "world_shaping" min = 920

[title]
format = "{honorific} {given} {family}{epithet_or_house}"   # missing pieces omitted
use_epithet = true
valence_cut = -250
agency_cut = 500                  # permille

[[arc]]  id = "exile_and_return"  enabled = true
[[archetype]]
id = "life_in_exile"
when = "story.time_away_from_home_share > 0.4 and story.max_rank_title < 'king'"
text = "text.tales.archetype.life_in_exile"
```

Title templates, era names, arc phrases and archetype texts all live in the pack's `text/*.toml` under `text.tales.*`, per language.

## 10. Output files and reproducibility

- Location: `<save>/tales/` (see `16-cross-platform.md` for per-OS paths).
- File names (sanitized, see `16-cross-platform.md` §5): `<world-name>_world_Y<end-year>.md`, `<character-name>_story.md`, optional `.pdf` siblings, and `assets/*.svg` for charts.
- Markdown: LF line endings, UTF-8, no timestamps. A header block records seed, pack IDs and versions, content hash, branch, sim time and Provisional/Final status. The same save yields byte-identical Markdown.
- Charts are generated as SVG by `ie-tales` itself (sparklines and line charts, no external dependency). Markdown references them; the PDF embeds them.

## 11. PDF backend

- `ie-tales` builds an internal **document model** (headings, paragraphs, lists, tables, images, page breaks, callouts, footnote-style source tags). Two renderers consume it: Markdown (always) and PDF.
- **Preferred PDF path: Typst.** The document model is emitted as Typst markup and compiled to PDF with the `typst` library (pure Rust, no LaTeX or browser needed, works on Windows, macOS and Linux). Embed fonts so output is identical everywhere: one open-licensed serif for body text (for example Libertinus Serif or Noto Serif) and a monospace for tables. Cover page, table of contents, page numbers and SVG charts are all supported.
- The `typst` crate's API changes between versions, so pin the version, wrap it behind a small `PdfBackend` trait, and record the choice in an ADR when implementing. Fallbacks, in order: spawn the `typst` CLI if installed; a simpler pure-Rust writer (`genpdf`) with plainer layout.
- **PDF failure never blocks Markdown.** If PDF rendering fails, the Markdown is still written and the error is reported.
- Not in scope: non-Latin scripts (CJK, Arabic) need additional bundled fonts. Bahasa Indonesia and English are fully covered.

## 12. CLI and TUI

```powershell
ie tales --save saves\tabudram --world --player --format md,pdf              # both reports
ie tales --save saves\tabudram --player --story primary --baseline 5 --final
ie tales --save saves\tabudram --world --style chronicle --lang id --out D:\reports
```

- TUI: `:tales` opens the Tales menu (generate world report, generate player report, await the verdict, open output folder). The History screen shows an "Era" overview using the same segmentation.
- `ConcludeStory` triggers the "Await history's verdict" prompt.

## 13. Testing

- **Golden reports**: for a fixed seed and short pack run, snapshot-test the Markdown output (`insta`) and its fact-source list.
- **No invented facts**: every sentence must reference at least one event ID; fuzz the composer with random event streams.
- **Tier thresholds**: synthetic inputs at each boundary produce the expected tier and title family.
- **Counterfactual sanity**: a null baseline (identical config) gives deviation ≈ 0; a deliberately strong intervention (test command that kills a ruler at year 20) gives a large deviation.
- **Reproducibility**: same save → byte-identical Markdown on Windows, macOS and Linux (CI cross-OS job).
- **File names**: property tests that sanitization never yields reserved Windows names, trailing dots or spaces, or path separators.
- **PDF smoke test**: the file exists, is non-trivial in size, has at least two pages, and fonts are embedded.

## 14. Milestones

- **M2.8**: world report v0 (Markdown, chronicle style, eras and top events). Needs the event participants table and culture stats.
- **M3.7**: player report, attribution, impact components, counterfactual baselines, tiers and titles, settling period.
- **M3.8**: PDF backend, charts, `novel` style, Bahasa Indonesia grammars.

See `14-roadmap.md`.
