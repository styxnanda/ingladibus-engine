# Ingladibus Engine (IE)

Ingladibus Engine is a deterministic, genre-agnostic **life-simulation engine** written in Rust. It simulates a world of autonomous people who live their own lives: they work, befriend, compete, pair up, raise children and die. Their children carry both genes and learned *life strategies* forward, generation after generation, until the player pauses or stops the world.

The first client is a terminal (DOS-style) UI. IE builds and runs on Windows, macOS and Linux, and saves are portable between them. The core never knows how it is displayed, so a graphical client (Bevy, Godot, Unity) can be added later without rewriting the engine.

## What makes IE different

1. **Strategies evolve, not just genes.** Every person carries a *strategy genome* (how they weigh wealth, family, status, safety, risk...). Children inherit it from their parents and culture, and adults copy strategies from people who succeed. Dynasties develop recognizable playbooks that nobody scripted.
2. **Every decision is explainable.** A "Why?" inspector shows the scored options behind any NPC's choice.
3. **History can be branched.** Because the simulation is fully deterministic, the player can fork the timeline at any past moment ("what if she never left the village?") and compare outcomes.
4. **Any genre, same engine.** Medieval village, modern city and sci-fi colony are data packs, not code forks.
5. **Runs forever, cheaply.** Discrete-event scheduling, lazy needs and history compaction keep centuries of simulation fast and bounded in memory.
6. **Tales.** Every playthrough can produce two auto-written reports: the world's chronology, and the player's life story with a measured impact and legacy (including a counterfactual "world without your choices" comparison) and a documentary-style title earned by that impact.

## Documentation map

| File | Contents |
|---|---|
| [CLAUDE.md](CLAUDE.md) | Rules and workflow for AI assistants building IE. **Read first if you are an AI.** |
| [docs/00-vision.md](docs/00-vision.md) | Vision, pillars, non-goals, glossary |
| [docs/01-architecture.md](docs/01-architecture.md) | Layering, crate layout, dependency rules, threading model |
| [docs/02-tech-stack.md](docs/02-tech-stack.md) | Toolchain, crates and why, dev environment (Windows) |
| [docs/03-simulation-core.md](docs/03-simulation-core.md) | Time, event queue, ECS, IDs, RNG, determinism rules |
| [docs/04-agents-and-ai.md](docs/04-agents-and-ai.md) | Traits, needs, utility AI, goals, memory, beliefs, explainability |
| [docs/05-lifecycle-and-genetics.md](docs/05-lifecycle-and-genetics.md) | Aging, mortality, courtship, reproduction, genetics, kinship |
| [docs/06-culture-and-strategy-evolution.md](docs/06-culture-and-strategy-evolution.md) | Strategy genome, dual inheritance, social learning (the core differentiator) |
| [docs/07-world-and-society.md](docs/07-world-and-society.md) | Locations, relationships, households, factions, economy |
| [docs/08-content-and-scenarios.md](docs/08-content-and-scenarios.md) | Data packs, schemas, expression DSL, storylets, director, scripting |
| [docs/09-protocol-and-clients.md](docs/09-protocol-and-clients.md) | Queries, commands, events, views, TUI design, future graphics clients |
| [docs/10-persistence-and-replay.md](docs/10-persistence-and-replay.md) | Saves, command journal, event log, replay, timeline branching |
| [docs/11-performance-and-scaling.md](docs/11-performance-and-scaling.md) | Budgets, memory layout, parallelism, level of detail, history compaction |
| [docs/12-testing-and-tooling.md](docs/12-testing-and-tooling.md) | Test strategy, determinism tests, soak tests, fuzzing, CI |
| [docs/13-decisions.md](docs/13-decisions.md) | Architecture decision records (ADRs) and open questions |
| [docs/14-roadmap.md](docs/14-roadmap.md) | MVP1 → MVP3 with milestones and acceptance criteria |
| [docs/15-tales.md](docs/15-tales.md) | Tales: world report and player report, tiers and titles, impact and counterfactual measurement, Markdown/PDF output |
| [docs/16-cross-platform.md](docs/16-cross-platform.md) | Windows/macOS/Linux support matrix, build prerequisites, cross-OS determinism, terminal and path rules |

## Status

Planning. Nothing is implemented yet. Start at **MVP1, milestone M1.1** in [docs/14-roadmap.md](docs/14-roadmap.md).
