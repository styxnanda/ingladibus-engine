# 08 — Content packs, DSL, storylets, director, scripting

## 1. Pack structure

```
packs/hamlet/
├─ pack.toml               # manifest
├─ calendar.toml
├─ lifecycle.toml          # stages, mortality, fertility
├─ genes.toml              # gene table and trait mappings
├─ traits.toml
├─ needs.toml
├─ strategy.toml           # axes, success metric, transmission params
├─ actions/*.toml
├─ goals/*.toml
├─ roles.toml              # occupations
├─ locations.toml          # authored world (or templates)
├─ economy.toml
├─ inheritance.toml
├─ storylets/*.toml
├─ director.toml
├─ tales.toml              # report tiers, titles, arcs, archetypes (see 15)
├─ names/*.toml            # naming grammars and lists
├─ text/en.toml, text/id.toml   # display strings by TextKey (clients use these)
├─ assets.toml             # client hints: glyphs/colors for TUI; sprites/models later
└─ scripts/*.rhai          # MVP3, optional
```

`pack.toml`:

```toml
id = "hamlet"
name = "text.pack.name"
version = "0.1.0"
engine = ">=0.1, <0.2"         # semver range of IE
depends = ["base"]
load_order = 10
seed_setup = "setup.toml"       # founders, initial households, starting year
```

### Loading pipeline (`ie-content`)
1. Resolve dependency order (topological, ties by `load_order` then ID).
2. Parse all TOML into raw def structs (`serde`). File size limit (default 4 MiB per file), total pack size limit, nesting depth limit.
3. **Merge**: later packs may add defs or `override` existing ones explicitly (`[override."base:hunger"]`). Silent duplicates are errors.
4. **Resolve references** (`"base:hunger"` → `NeedId(3)`), interning IDs in sorted order.
5. **Compile** DSL expressions to bytecode, type-checking against the schema.
6. **Validate** semantic rules (every action has a duration, stage ages ascending, fertility curve within 0..1, no unreachable stage, all `TextKey`s exist in at least one language file, etc.).
7. Produce an immutable `ContentDb` (`Arc`) + `content_hash` (blake3 over the canonical compiled form) stored in saves.

All errors are collected (not fail-fast) and reported with file, line, column and a fix hint. `ie validate --pack packs/hamlet` prints them; this output is snapshot-tested with `insta`.

### Schemas
Every raw def struct derives `JsonSchema` (`schemars`). `ie schema --out schemas/` emits JSON Schemas so editors can autocomplete and validate TOML.

## 2. Content IDs and text

- Namespaced IDs: `pack:local_id`. Internally interned to dense integer IDs per category (`ActionId(u16)`, `NeedId(u8)`, ...).
- No display text in defs. `label = "text.action.work_field"`. Language files map keys to text; clients resolve. This keeps the sim language-free and allows Bahasa Indonesia and English packs side by side.

## 3. Expression DSL

A small, safe, typed language for conditions, utility inputs and effects.

### Syntax (examples)
```
self.age >= years(16) and self.stage == 'adult'
self.need('hunger') > 0.8 or self.has_tag('sick')
rank_pct(self.wealth_total, settlement) * 0.5 + self.trait('ambition') * 0.5
target.rel(self).affinity < -0.5 and self.remembers('betrayed_by', target)
count(settlement.persons where it.occupation == 'hamlet:smith') == 0
```
Effects (statements):
```
self.money += 50
target.rel(self).affinity -= 0.2
self.add_tag('veteran')
self.memory('fought_in_war', valence = 0.3, salience = 0.9)
spawn_storylet('hamlet:grudge_followup', in = days(30), with = { a = self, b = target })
```

### Semantics
- Types: `bool`, `num` (fixed-point internally: i64 scaled by 1000), `time`, `id<Category>`, `person`, `location`, `household`, `list<T>`.
- Context roots: `self`, `target`, `world`, `settlement`, `household`, storylet roles (`a`, `b`, ...), `it` inside `where`.
- No loops except bounded comprehensions (`count/any/all/sum ... where ...`) over engine-provided collections, with a max iteration budget per evaluation (default 10,000; exceeding it is a content error logged once and the expression evaluates to false/0).
- No IO, no recursion, no user-defined functions (functions come from a registered builtin table).
- Compiled to a compact stack bytecode `Vec<Op>`; evaluation is allocation-free in the common case.
- Builtins are registered in one table with type signatures; adding a builtin is a one-line registration + implementation, and it automatically appears in validator errors and generated docs (`ie docs builtins`).

Parser: `winnow`. Fuzz target: `fuzz/dsl_parse` and `fuzz/dsl_eval` (random valid ASTs evaluated against a small world must never panic).

## 4. Storylets

Storylets are content-defined events. Most narrative and "trend" content lives here.

```toml
[[storylet]]
id = "hamlet:bad_harvest"
scope = "settlement"                         # world | settlement | household | person | pair
trigger = "periodic"                         # periodic | on_event | director | scheduled
period = "1y"; at = "season:autumn"
weight = "0.15 + 0.3 * world.drought_level"
requires = "settlement.has_tag('farming')"
cooldown = "3y"
tension = 25                                 # director bookkeeping (§5)

effects = [
  "settlement.resource('food').mul(0.5)",
  "settlement.add_modifier('famine', duration = days(240))",
]
chronicle = { importance = 60, text = "text.chronicle.bad_harvest" }

[[storylet]]
id = "hamlet:rivals_duel"
scope = "pair"
trigger = "on_event"; on = "RelationshipChanged"
roles = { a = "event.subject", b = "event.other" }
requires = "a.rel(b).affinity < -0.7 and a.trait('aggression') > 0.6 and a.stage == 'adult' and b.stage == 'adult'"
weight = "a.strategy('aggression')"
choices = [   # resolved by a's utility scoring, not by the player (unless a is player-controlled)
  { id = "fight",  utility = "a.trait('courage')", effects = ["contest('duel', a, b)"] },
  { id = "back_down", utility = "1 - a.trait('courage')", effects = ["a.reputation -= 0.1", "a.memory('humiliated', other = b)"] },
]
```

- **Choices** are scored with the same utility machinery as actions, so NPC personalities and strategies decide storylet branches. If the role is the player's possessed person, the choice is presented to the player (and the sim pauses if the pack says `pause_for_player = true`).
- Storylet instances that span time (`duration`, follow-ups via `spawn_storylet`) are ECS entities.
- Storylet selection for `periodic` triggers: at the scope's tick, gather eligible storylets, compute weights, pick at most `max_per_tick` with the `Storylet` stream.

## 5. Director (drama manager)

Pure emergence can stagnate or spiral. The director nudges pacing using storylets tagged `director`.

```toml
[director]
profile = "balanced"           # packs can ship several: calm, balanced, harsh, chaotic
tick = "30d"
target_tension = { base = 30, wave_period = "8y", wave_amplitude = 20 }   # rising and falling arcs
tension_decay_per_tick = 5
stagnation_checks = [
  { metric = "population_growth_10y", below = -0.4, inject_tags = ["relief", "immigration"] },
  { metric = "population_growth_10y", above = 2.0, inject_tags = ["hardship", "disease"] },
  { metric = "culture_variance_mean", below = 0.02, inject_tags = ["novelty", "outsider"] },
  { metric = "gini_wealth", above = 0.8, inject_tags = ["unrest"] },
  { metric = "notable_events_last_5y", below = 3, inject_tags = ["opportunity", "conflict"] },
]
```

- The director tracks a `tension` score (sum of recent storylet `tension` values with decay) and a target curve. Below target: favor tension-raising storylets; above: favor relief.
- Stagnation checks protect against the classic failure modes of open-ended sims (explosion, collapse, monoculture, extreme inequality, boredom).
- The director never edits state directly; it only schedules storylets. Every intervention is a domain event (`DirectorIntervened { reason }`) visible in the chronicle's debug view, so it is explainable.

## 6. Chronicle

- Domain events with `importance ≥ threshold` (pack-configurable, default 50) are written to the chronicle table.
- Importance is boosted for notable persons (high reputation, faction leaders, player-followed, long lineages).
- Text is rendered by clients from `TextKey` + parameters (no text stored in the sim). A simple template grammar supports variation (`{a.name} {pick: fell | was slain | perished} in the duel against {b.name}`), with `pick` resolved deterministically from the event ID.
- Person "legend" pages: birth, partnerships, children, notable deeds, strategy lineage, death; assembled from the event log on demand.

## 7. Scripting (MVP3): Rhai

For logic too complex for the DSL (custom contests, procedural generation, complex choices).

- Scripts are called from DSL via `script('pack:fn_name', args...)` or as storylet effects.
- Engine config: `set_max_operations(100_000)`, `set_max_call_levels(32)`, `set_max_string_size(4096)`, `set_max_array_size(1024)`, `set_max_map_size(256)`; no module resolver for filesystem; no `eval`.
- Scripts receive a **read-only view** plus an effect buffer API (`fx.add_money(person, 50)`); effects are validated and applied by the engine after the script returns. Scripts never get `&mut World`.
- Script RNG: provided by the engine as `rng.range(a, b)` bound to the deterministic stream.
- Script failures (limit exceeded, runtime error) log once per script per run and the effect is skipped. Never crash the world.

## 8. Reference packs

| Pack | Purpose | MVP |
|---|---|---|
| `base` | Generic needs, stages, traits, strategy axes, default calendar, generic actions. | 1 |
| `hamlet` | Pre-industrial farming village, ~50 founders. Reference for tests and balancing. | 1–2 |
| `metro` | Modern city: jobs, rent, education, careers, dating. Proves genre independence. | 3 |
| `colony` | Sci-fi outpost: artificial gestation option, resource scarcity, external threats. | 3 |

Genre independence is proven when `metro` and `colony` need **zero engine code changes** beyond new DSL builtins or generic features.
