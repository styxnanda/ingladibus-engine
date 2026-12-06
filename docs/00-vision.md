# 00 — Vision, pillars and glossary

## 1. One-sentence vision

A world of autonomous people whose families, cultures and life strategies evolve across generations, running indefinitely on a laptop, in any genre, with every outcome explainable and every history replayable.

## 2. Player experience

The player is an **observer and occasional nudger**, not the driver. The world runs in **real time with pause** (see ADR-002):

- The clock runs at selectable speeds: paused, 1x, 10x, 100x, 1000x, max.
- Pausing freezes everything. While paused, the player can inspect anyone, browse family trees, read the chronicle and queue actions.
- "Step one day" and "step to next notable event" give a turn-based feel on demand.
- The player may possess or follow one person (play *as* them), or act as a distant force (a "god", director, or institution), depending on the scenario pack.
- The game never ends on its own. Extinction is a possible outcome, after which the player can branch from an earlier point.

## 3. Pillars (every feature must serve at least one)

| # | Pillar | Meaning |
|---|---|---|
| P1 | **Autonomous lives** | Every person pursues their own needs and goals without the player. |
| P2 | **Generational depth** | Genes, strategies, wealth, grudges and names pass down. Lineages matter. |
| P3 | **Evolving strategies** | How people *choose* to live evolves through inheritance and imitation. |
| P4 | **Explainability** | Any decision or outcome can be traced back to its causes. |
| P5 | **Determinism and branching** | Same seed + same commands = same world. Any moment can be forked. |
| P6 | **Genre-agnostic content** | Genres, eras, species and rules are data packs, not engine code. |
| P7 | **Runs forever, cheaply** | Centuries of history on modest hardware with bounded memory. |
| P8 | **Client-agnostic** | Terminal first; graphics later as just another client. |
| P9 | **Tales** | The world and the player's life can be told back as readable, measured, reproducible accounts (see `15-tales.md`). |

## 4. Non-goals (at least until after MVP3)

- Graphical rendering of any kind inside the engine.
- Multiplayer or networked play (the separate-process design leaves room for it later).
- Physics, pathfinding on continuous space, or tile-level spatial simulation. Space is a graph of locations.
- LLM-driven decisions. An LLM may later *decorate* text; it must never decide outcomes (it would break determinism).
- A visual editor for content. Packs are text files plus a validator.
- Historical accuracy for real-world periods. Packs may aim for it; the engine doesn't enforce it.

## 5. Inspirations (study these, don't copy them)

- **Dwarf Fortress**: raws (data-driven content), Legends mode (history compaction and chronicles).
- **RimWorld**: storyteller (director) concept, defs in XML.
- **Crusader Kings**: dynasties, traits, inheritance, character-driven strategy.
- **The Sims**: needs + utility AI with advertised actions.
- **Creatures**: genetics feeding behavior.
- **Fallen London / Storylets**: quality-based narrative.
- **Dual inheritance theory** (Boyd & Richerson): genes and culture as two inheritance channels; payoff-biased and conformist transmission.
- **Avida / Tierra**: open-ended artificial life.

## 6. Glossary

| Term | Definition |
|---|---|
| **Person** | An autonomous agent. The main entity type. |
| **Living / Historical** | A living person is a full ECS entity. A historical person is a compact record after death. |
| **SimTime** | Simulation time in ticks. 1 tick = 1 simulated minute. |
| **Event (sim event)** | A scheduled future occurrence in the event queue (e.g. "decide at t=1440"). Internal. |
| **Domain event** | Something that happened, emitted to clients and logs (e.g. `Born`). Public. |
| **Command** | A request from a client to the simulation (e.g. `Pause`, `Nudge`). |
| **View** | A snapshot slice of world state that a client subscribed to. |
| **Need** | A drive that changes over time (hunger, belonging, stress). |
| **Trait** | A stable personality/physical value expressed from genes and upbringing. |
| **Genome** | Heritable biological values (alleles) defined by the pack's gene table. |
| **Strategy genome** | Heritable *cultural* values: weights that shape life decisions. |
| **Action** | Something a person can do, defined in a pack, scored by utility AI. |
| **Life goal** | A long-term objective decomposed into steps by the planner. |
| **Storylet** | A data-defined event with preconditions, weights and effects. |
| **Director** | The system that paces drama by choosing and injecting storylets. |
| **Pack** | A folder of content (TOML + optional scripts) defining a scenario. |
| **Chronicle** | Generated history of notable events and people. |
| **Branch** | A new timeline forked from a past moment of an existing one. |
| **LOD tier** | How detailed a person's simulation is (Focus, Active, Dormant). |
| **Golden hash** | A stored hash of world state after a fixed run, used to detect nondeterminism. |
| **Tales** | The report generator: a world report and a player report per playthrough (`15-tales.md`). |
| **Protagonist** | A person the player possessed. A story is the line of protagonists in one playthrough. |
| **Impact Score** | 0..1000 measure of what a protagonist changed and left behind; selects the tier and title. |
| **Baseline** | A counterfactual run of the same world in which the protagonist is left to ordinary NPC AI, used to measure impact. |
