# 05 — Lifecycle, reproduction and genetics

Everything here is driven by pack parameters. Numbers below are `base`/`hamlet` defaults.

## 1. Life stages

Pack-defined in `lifecycle.toml`:

```toml
[[stage]]
id = "infant";  from_age = "0y";  ai = false
[[stage]]
id = "child";   from_age = "3y";  ai = "limited"     # play, learn, help
[[stage]]
id = "youth";   from_age = "13y"; ai = true; can_court = false
[[stage]]
id = "adult";   from_age = "16y"; ai = true; can_court = true; can_work = true   # coming of age
[[stage]]
id = "elder";   from_age = "60y"; ai = true; work_efficiency = 0.6
```

- `Birthday` events fire yearly per person. On each birthday: update stage if needed, schedule next birthday, adjust need rates, reroll nothing else (mortality is handled separately, §2).
- **Coming of age** (entering a stage with `coming_of_age = true`, default `adult`): finalize traits (04 §1), initialize the strategy genome (06 §4), pick initial life goals, may leave household.

## 2. Mortality

Use a **Gompertz–Makeham** hazard: `h(age) = a·e^(b·age) + c` (per year), multiplied by modifiers.

```toml
[mortality]
gompertz_a = 0.00005     # baseline at age 0 (excl. infancy)
gompertz_b = 0.085       # aging rate
makeham_c  = 0.002       # age-independent background risk
infant_extra = { until = "5y", rate = 0.03 }   # pre-modern infant mortality, per year
modifiers = [
  { when = "self.health < 0.3", mult = 3.0 },
  { when = "self.need('hunger') > 0.9", mult = 2.0 },
  { when = "self.wealth_tier == 'rich'", mult = 0.7 },
]
```

**Scheduling death without daily rolls:**

1. At birth (and whenever modifiers change materially, e.g. health tier change, famine starts), sample a death time from the hazard by inverse transform: draw `u ~ U(0,1)` from the `Mortality` stream, find the age where cumulative hazard `H(age) = -ln(u)` (closed form for Gompertz–Makeham with Newton iteration; with piecewise modifiers, integrate piecewise per year — at most ~120 steps).
2. Store `Vitality.death_at` and schedule `HealthCheck` at that time with the current `death_gen`.
3. If modifiers change, bump `death_gen` and resample **conditionally on having survived to now** (same method, starting from current age, new `u` from the stream salted with the change time).
4. When `HealthCheck` fires and is not stale → the person dies (cause = dominant hazard component at that moment: aging, illness, starvation, accident, violence via storylet).

Violent and accidental deaths also come directly from actions/storylets (`effects = ["target.die('duel')"]`).

### Death processing
1. Emit `Died { person, cause, causes, age }`.
2. Resolve partnership (partner becomes widowed; memory episode for family).
3. Inheritance (07 §5): wealth and assets go to heirs per pack inheritance rules.
4. Dependents re-homed (other parent, older sibling, grandparent, household, or orphan status).
5. Remove from ECS, write `HistoricalPerson` record (11 §5), update indexes.

## 3. Courtship and partnership

```
CourtshipTick(person) every 30 sim days while adult, unpartnered, and willing
  candidates = known persons (beliefs) + co-located persons, filtered by:
      can_court stage, eligibility rules (pack), kinship below taboo threshold (§6),
      not already partnered (unless pack allows polygamy)
  attraction(a→b) = Σ weighted terms (pack-defined):
      trait similarity / complementarity, perceived wealth & status (weighted by a's strategy),
      age-difference curve, existing affinity, physical traits, faction/culture match
  pick best by weighted random (top 3), add `court` action bonus toward that target
On successful courtship actions accumulating to threshold on BOTH sides → Partnered event
```

- Partnership types are pack data (`marriage`, `union`, `contract`), with rules: monogamous/polygamous, divorce allowed, who moves household, surname rules (`patrilineal`, `matrilineal`, `hyphen`, `none`).
- Separation can happen through storylets (affinity below threshold for long periods + strategy disposition).

## 4. Conception, pregnancy and birth

```toml
[fertility]
# Per-month conception probability for a partnered couple by the bearer's age (piecewise linear).
curve = [ ["16y", 0.15], ["25y", 0.20], ["35y", 0.12], ["40y", 0.05], ["45y", 0.0] ]
desire_weight = "avg(self.strategy('family'), partner.strategy('family'))"   # scales probability
pregnancy_duration = "270d"
twins_chance = 0.012
max_children_soft = "world.culture('ideal_family_size')"   # reduces desire past this
```

- A `Conception` check is scheduled monthly for eligible bearers; probability = `curve(age) × desire × health × resource factor`. On success, set `Fertility.pregnant_until`, schedule `Birth`.
- `Birth`: create child entity(ies), assign `PersonId`, name (naming rules from pack, e.g. after grandparents with probability), genome (§5), lineage, household, initial needs; schedule child's `Birthday`, `HealthCheck`. Childbirth mortality risk for the bearer is a pack parameter (`childbirth_risk` with modifiers).
- Emit `Born { child, mother, father, location }`.
- Packs for non-human species or sci-fi (clones, artificial gestation) can override via `reproduction_mode = "sexual" | "asexual" | "scripted"`.

## 5. Genetics

### Gene table (pack-defined, `genes.toml`)

```toml
[[gene]]
id = "g_strength";  alleles = "u16"; init = { dist = "normal", mean = 500, sd = 120 }
expression = "additive"            # additive | dominant_high | dominant_low | recessive_threshold
mutation = { rate = 0.01, sd = 40 }

[[gene]]
id = "g_hereditary_illness"; expression = "recessive_threshold"; threshold = 800
init = { dist = "bernoulli", p = 0.03, high = 900, low = 100 }

[[trait_mapping]]
trait = "strength"; genes = [["g_strength", 1.0]]; heritability = 0.5
[[trait_mapping]]
trait = "intelligence"; genes = [["g_cog_a", 0.5], ["g_cog_b", 0.5]]; heritability = 0.5
```

### Representation and inheritance

```rust
pub struct AllelePair(pub u16, pub u16);   // diploid
pub struct Genome { pub alleles: Box<[AllelePair]> }   // index = gene index in pack order
```

- **Inheritance**: for each gene, the child gets one allele from each parent, chosen with the `Genetics` RNG stream. MVP1: genes independent (no linkage). Post-MVP3 option: chromosomes with linkage groups.
- **Mutation**: each inherited allele mutates with `rate`, adding normal noise `sd`, clamped to 0..=1000.
- **Expression**: `additive` = mean of alleles; `dominant_high` = max; `dominant_low` = min; `recessive_threshold` = trait/condition only if both alleles ≥ threshold.
- Founders (initial population) sample from `init` distributions, optionally per founder group (packs can define distinct founding populations).

## 6. Kinship and inbreeding

- **Kinship coefficient** φ(a,b) computed from lineage up to `kinship_depth` generations (default 4) with memoization in a small LRU cache (cleared yearly). Historical records keep parent IDs, so lineage survives death.
- Pack rules: `taboo_kinship = 0.0625` (first cousins and closer are forbidden) or a softer `kinship_penalty` curve in attraction.
- Inbreeding consequence: offspring's `frailty` increases with φ(parents); recessive conditions appear naturally through §5.
- Small isolated populations will show real founder effects. That is a feature.

## 7. Demographic sanity targets (hamlet pack, used in tests)

Measured over 300 years from 50 founders in headless runs (median of 20 seeds):

| Metric | Target band |
|---|---|
| Life expectancy at birth | 30–45 years |
| Life expectancy at age 16 | +30 to +45 years |
| Children per adult who partnered | 3–6 |
| Population after 300y | within 0.3× – 20× of start, and not extinct in ≥ 80% of seeds |
| Generations reached | ≥ 10 |

These bands live in `tests/demography.rs` and fail the build if the hamlet pack drifts outside them.
