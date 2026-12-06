# 06 — Culture and strategy evolution (the core differentiator)

Most life sims give NPCs fixed personalities and scripted ambitions. In IE, **how a person approaches life is itself inherited, imitated and selected**. Over generations, families and communities develop distinct playbooks (merchant dynasties, warrior clans, pious farming families) that nobody authored. This is IE's signature feature; protect its quality above all else in MVP3.

## 1. Concepts

| Concept | Meaning |
|---|---|
| **Strategy genome** | A vector of weights describing what a person values and how they act. Cultural, not biological. |
| **Dual inheritance** | Children receive genes (05) *and* a strategy genome (this doc), through different rules. |
| **Social learning** | Adults revise their strategy by imitating others they believe are successful, or by conforming to their community. |
| **Success metric** | A pack-defined measure of how well a life is going; it is what imitation is biased toward. |
| **Culture** | The aggregate strategy (mean + variance) of a group: household, settlement, faction. |

## 2. The strategy genome

Pack-defined axes (`strategy.toml`). Base pack defaults:

```toml
[[axis]] id = "wealth"       # value placed on accumulating money/assets
[[axis]] id = "family"       # desire for partner and children, care investment
[[axis]] id = "status"       # pursuit of reputation, titles, power
[[axis]] id = "sociality"    # time spent on relationships
[[axis]] id = "risk"         # willingness to take gambles (migration, crime, ventures)
[[axis]] id = "work_ethic"
[[axis]] id = "loyalty"      # stick with household/faction vs opportunism
[[axis]] id = "piety"        # adherence to norms/religion/tradition
[[axis]] id = "aggression"   # conflict vs cooperation
[[axis]] id = "investment_in_children"   # quantity vs quality tradeoff
```

```rust
pub struct Strategy { pub weights: SmallVec<[Permille; 12]>, pub lineage_tag: StrategyLineageId, pub last_revised: SimTime }
```

### Where it acts
- **Utility bias** (04 §4): each action tag maps to axes (`work → work_ethic, wealth`; `court → family`; `socialize → sociality`). `strategy_bias = Π (0.5 + axis_weight)` over mapped axes, normalized.
- **Goal desirability** (04 §6).
- **Courtship attraction** weights (05 §3).
- **Fertility desire** (05 §4).
- **Resource allocation** (07 §4): how a household splits income across consumption, savings, children, status spending.

## 3. Success metric

Pack-defined, evaluated at `YearlyReview`:

```toml
[success]
# Each term returns 0..1; weights reflect what this SOCIETY rewards (not what the individual values).
terms = [
  { expr = "rank_pct(self.wealth_total, settlement)", weight = 0.3 },
  { expr = "clamp(self.living_children / 4.0)",       weight = 0.3 },
  { expr = "rank_pct(self.reputation, settlement)",   weight = 0.2 },
  { expr = "self.wellbeing",                          weight = 0.2 },
]
visibility = "beliefs"     # others judge success through what they BELIEVE, not truth
```

The separation matters: individuals value things via their strategy; society rewards things via the success metric. Mismatches create pressure, and different packs (or different eras, via storylets changing weights) select for different strategies. Changing these weights mid-game is how "trends" (your original requirement) shift a culture over decades.

## 4. Transmission rules

### 4.1 Vertical (parents → child), at coming of age
```
child.strategy[axis] = clamp(
      w_parent   * mean(mother[axis], father[axis])      // default 0.5
    + w_culture  * household_or_settlement_mean[axis]    // default 0.3
    + w_mentor   * mentor[axis] (if any, else culture)   // default 0.2
    + noise ~ N(0, mutation_sd = 40)
)
```
Weights are pack config. The child records `lineage_tag` inherited from the parent with the higher success, so strategy lineages can be traced in the chronicle ("the Wiryo way").

### 4.2 Oblique/horizontal (adult learning), at YearlyReview
1. Compute own success `s_self`.
2. Pick up to `M = 5` models from beliefs: known adults, weighted by relationship strength and prestige.
3. **Payoff-biased copying**: pick model `m` with the highest believed success. If `s_m > s_self`, copy probability `p = β · (s_m - s_self)` (β default 0.5), scaled by the person's `openness` and inversely by age (older people change less).
4. If copying: `self[axis] += α · (m[axis] - self[axis])` for each axis (α default 0.3, partial adoption).
5. **Conformist bias**: additionally, with weight `γ` (default 0.1), move toward the local majority on each axis (exaggerated pull toward the mode, not the mean, to create real conformity dynamics).
6. **Exploration**: with small probability `μ` (default 0.02), randomly perturb one axis (innovation).
7. Emit `StrategyRevised { person, model, delta_summary }` when change exceeds a threshold (for the chronicle and the "why").

All randomness uses the `Learning` stream. All reads use the start-of-review state (no order effects when many review on the same day: compute all revisions in parallel from a read-only world, apply sorted by `PersonId`).

## 5. Culture aggregates

- Maintained per settlement, household and faction: running mean and variance per axis, plus a modal bucket histogram (10 buckets per axis) for conformist bias.
- Updated incrementally on births, deaths, migration and strategy revisions (no full recompute except in the yearly world tick, which also corrects drift).
- Exposed to content: `world.culture('family')`, `settlement.culture_var('risk')`.
- **Cultural divergence** between settlements is measured as distance between culture vectors. When high, packs can trigger storylets (schisms, prejudice, trade friction).

## 6. Why this produces interesting history

- Families where `investment_in_children` is high have fewer, better-resourced children; families where it's low have many. Which wins depends on the environment (famine years punish quantity; plague years punish quality). Over centuries, the hamlet's culture shifts as conditions change.
- Successful outliers attract imitation, so a single charismatic merchant can reshape a village's values in one generation.
- Conformity creates stable traditions that resist change until a shock (storylet: war, new technology) changes what the success metric rewards.

## 7. Required tooling (MVP3 acceptance)

- **Culture view** in the TUI: per-settlement axis bars with trend arrows over the last 50 years.
- **Strategy lineage view**: tree of `lineage_tag`s showing which playbooks spread and which died out.
- **Headless experiment mode**: `ie headless --sweep strategy.beta=0.2,0.5,0.8 --seeds 20` writing CSV of culture means per decade, so you can verify the dynamics are real and tune them.

## 8. Calibration checks (tests)

- With learning disabled (β=γ=μ=0), culture means change only through vertical transmission and selection; verify drift is small in a stable environment.
- With a success metric that rewards only wealth, the `wealth` axis mean must increase over 200 years in ≥ 80% of seeds.
- Changing the success metric mid-run (via a test storylet) must shift the corresponding axis within ~3 generations.
