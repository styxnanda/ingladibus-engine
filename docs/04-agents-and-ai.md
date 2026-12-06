# 04 — Agents and decision-making

People decide what to do with **utility AI** (score every available action, pick a good one) for short-term behavior, plus a light **HTN-style planner** for long-term life goals. Personality and the strategy genome (06) bias both.

## 1. Traits

- Traits are pack-defined (`traits.toml`). The `base` pack ships a Big-Five-inspired default: `openness`, `conscientiousness`, `extraversion`, `agreeableness`, `neuroticism`, plus `ambition`, `greed`, `courage`, `piety`, `libido`, `intelligence`, `strength`.
- Stored as `Permille` in `Traits`. The expressed value is computed **once** at coming-of-age (and at birth for children) from genes and upbringing:

```
trait = clamp( genetic_component * heritability
             + upbringing_component * (1 - heritability)
             + noise )
genetic_component    = expressed gene value(s) mapped by the trait def (05 §5)
upbringing_component = mean of parents' traits (if present) blended with household culture mean
```

- Traits can drift slowly through life events if a storylet's effects say so (`effects = ["self.trait('courage') += 20"]`), capped per year by `max_trait_drift_per_year` in pack config.

## 2. Needs (lazy evaluation)

Needs change continuously but are **not ticked**. Each need stores a value at a reference time and a rate:

```rust
pub struct NeedState { pub value_at_ref: Permille, pub ref_time: SimTime, pub rate_per_day: i32 /* permille/day, can be negative */ }

impl NeedState {
    pub fn value(&self, now: SimTime) -> Permille {
        let days_x1000 = (now.0 - self.ref_time.0) * 1000 / DAY;
        let delta = (self.rate_per_day as i64 * days_x1000 as i64) / 1000;
        Permille::clamp_i64(self.value_at_ref.0 as i64 + delta)
    }
    pub fn set(&mut self, now: SimTime, v: Permille, rate: i32) { self.value_at_ref = v; self.ref_time = now; self.rate_per_day = rate; }
}
```

- Need defs (`needs.toml`): ID, base decay rate, rate modifiers (by trait, life stage, activity), thresholds with names (`comfortable`, `urgent`, `critical`), and consequences at `critical` (e.g. health damage, forced decision).
- When the rate or value changes (action starts/ends), the system computes when the next threshold will be crossed and schedules `NeedThreshold(person, need)` at that time (cancellable via token). Quiet persons cost zero CPU between decisions.
- Rate changes while performing an action: an action def declares need effects as rates (`hunger: -300/h while eating`) and/or lump sums on completion.

## 3. Actions

Defined in packs (`actions/*.toml`). Example:

```toml
[[action]]
id = "hamlet:work_field"
label = "text.action.work_field"
duration = "8h"
requires = "self.occupation == 'hamlet:farmer' and self.stage == 'adult' and world.season != 'winter'"
location = "role_workplace"           # where it happens; moving there is implicit (adds travel time)
need_rates = { energy = "-80/h", stress = "+10/h" }
on_complete = ["self.money += world.wage('hamlet:farmer')", "self.skill += 2"]
interruptible = true
tags = ["work", "outdoor"]

[[action.consideration]]               # utility inputs (see §4)
input = "self.need('money_security')"
curve = { type = "logistic", k = 10.0, mid = 0.4, invert = true }
weight = 1.0

[[action.consideration]]
input = "self.need('energy')"
curve = { type = "linear", slope = 1.0, offset = 0.0 }

[[action.consideration]]
input = "self.strategy('work_ethic')"
curve = { type = "linear", slope = 0.6, offset = 0.4 }
```

Action categories every pack is expected to provide (the base pack ships generic versions): rest, eat, socialize, work, court, care_for_child, travel, idle, plus scenario-specific ones.

Social actions target another person. Target selection: candidates are people at the same location plus top-N known contacts (default N = 8, by relationship strength), each scored as a separate option (`action × target`).

## 4. Utility scoring

For each candidate option (action, optional target):

```
score = product over considerations c of  curve_c(input_c)   (each in 0..1)
compensated: modification = 1 - 1/n ;  c' = c + (1 - c) * modification * c   (Dave Mark's makeup factor)
final = compensated_product * action_base_weight * strategy_bias(action.tags) * momentum(action)
```

- **Response curves**: `linear`, `quadratic` (exponent), `logistic`, `logit`, `step`, `piecewise` (points). Implemented in `ai/curves.rs` using `libm`.
- **Inputs** are DSL expressions (08 §3) returning a number normalized to 0..1.
- **strategy_bias**: multiplies by the person's strategy weights for the action's tags (06 §2). This is how culture shapes behavior.
- **momentum**: small bonus (×1.1) to continue the current activity, avoids dithering.
- **Selection**: take the top K (default 3) options; choose by weighted random among those within 85% of the best score using the `Decision` RNG stream. `neuroticism`/`openness` can widen K (more erratic or exploratory people).
- **Early-out**: options failing `requires` are skipped before scoring. Precompile `requires` per action and cache stage/occupation filters into an index (`actions_by_stage_role`) to avoid scanning all actions.

### Decision triggers
A person schedules `Decide` when: their current action completes, a need crosses an `urgent` threshold, they're interrupted by an event (storylet, someone's social action targeting them), or a periodic fallback (default every 4 sim hours if idle).

## 5. Explainability ("Why?" trace)

Every decision can produce a `DecisionTrace`:

```rust
pub struct DecisionTrace {
    pub person: PersonId, pub time: SimTime,
    pub options: Vec<OptionTrace>,       // top 10 by score
    pub chosen: usize,
    pub rng_roll: u32,
}
pub struct OptionTrace { pub action: ActionId, pub target: Option<PersonId>, pub final_score: u32,
                         pub factors: SmallVec<[(FactorLabel, f32 /*input*/, f32 /*curve out*/); 6]>,
                         pub strategy_bias: f32 }
```

- Traces are **not stored for everyone** (too costly). The sim keeps traces only for persons in the `Focus` LOD tier and those on the client's "watched" list, in a ring buffer of the last 32 decisions each.
- For anyone else, the "Why?" panel requests `ViewRequest::ExplainLastDecision(person)`; the sim **recomputes** it deterministically from the snapshot at that time if available, otherwise explains the current state ("what would they do now and why").
- Outcome explanations (why did X die / marry Y) come from the **cause chain** stored on domain events: each domain event carries `causes: SmallVec<[CauseRef; 3]>` (e.g. `Died { cause: Illness, causes: [Storylet(plague_17), Need(hunger critical)] }`).

## 6. Life goals and planning (MVP2 basic, MVP3 full)

Long-term goals are chosen at coming-of-age and at yearly review:

```toml
[[goal]]
id = "hamlet:own_land"
desirability = "self.strategy('wealth') * 0.6 + self.strategy('family') * 0.3"
satisfied = "self.owns_tag('land')"
methods = [                                 # HTN-style: ordered alternatives, each a sequence
  { when = "self.money >= world.price('land')", steps = ["buy_land"] },
  { when = "true", steps = ["goal:save_money(world.price('land'))", "buy_land"] },
  { when = "self.strategy('risk') > 0.7", steps = ["claim_wild_land"] },
]
```

- A person holds 1–3 active goals. The planner expands the first applicable method into steps; each step either maps to an action (gives that action a goal bonus in utility scoring) or a sub-goal.
- Goals don't override needs: they add a `goal_bonus` consideration. A starving person still eats.
- Goal completion/failure is recorded in memory and feeds the success metric (06 §3).

## 7. Memory

```rust
pub struct Episode { pub time: SimTime, pub kind: EpisodeKind, pub other: Option<PersonId>,
                     pub valence: SPermille, pub salience: Permille }
pub struct Memory { ring: ArrayVec<Episode, 32> }    // capacity pack-configurable at compile time per tier
```

- Episodes are created by notable events (met someone, was helped/harmed, lost a child, goal succeeded).
- When full, the lowest `salience × recency` episode is evicted. Salience decays yearly; very high-salience episodes (trauma, marriage) decay slowly.
- Memory feeds: relationship updates, storylet conditions (`self.remembers('betrayed_by', other)`), and the chronicle.

## 8. Beliefs (what a person knows)

People act on what they **know**, not global truth (key to believable behavior and to gossip/intrigue later).

- `Beliefs` is a sparse map `PersonId → KnownFacts` (bitflags + a few values: perceived wealth, perceived reputation, known partner, last seen location, last update time).
- Updated by: direct interaction, co-location, gossip (a socialize action may transfer a fact with probability based on trust).
- Capacity bounded (default 64 entries, evict least-recently-updated with low relationship strength).
- MVP2 uses beliefs for target selection and social learning (06: you can only imitate success you *believe* in). Full gossip mechanics: post-MVP3.

## 9. Children and dependents

- Life stages restrict actions (infants: none; children: play/learn/help; elders: reduced work).
- Infants and young children don't run utility AI; caretakers have a `care_for_child` action whose utility rises with the child's needs. Neglect has consequences (child health, child's later traits via upbringing component, memory episodes).
