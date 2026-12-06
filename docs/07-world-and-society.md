# 07 — World and society

## 1. Space: a graph of locations

No tiles, no coordinates required. Space is a directed graph:

```rust
pub struct Location {
    pub def: LocationDefId,            // pack type: "hamlet:field", "metro:office_tower"
    pub name: NameId,
    pub parent: Option<LocationKey>,   // hierarchy: region > settlement > district > building > room
    pub capacity: Option<u32>,
    pub owner: Option<OwnerRef>,       // person, household, faction
    pub tags: TagSet,
    pub resources: SmallVec<[ResourceStock; 4]>,
    pub occupants: SmallVec<[PersonId; 8]>,   // maintained index
}
pub struct Edge { pub from: LocationKey, pub to: LocationKey, pub travel: SimTime /*duration*/, pub cost: Money, pub requires: Option<CondId> }
```

- Travel time between non-adjacent locations: shortest path (Dijkstra) over `travel`, cached per settlement, invalidated when edges change.
- Optional coordinates (`pos = [x, y]`) in pack data are used only by clients (map rendering), never by the sim.
- World generation for MVP1–2 is **authored** (pack defines locations). MVP3 adds a simple **procedural settlement generator** from templates (`settlement_template.toml`: required buildings, counts, edges), seeded via the `WorldGen` stream.

## 2. Relationships

Stored in a dedicated sparse structure, not on persons:

```rust
pub struct RelKey(PersonId, PersonId);            // ordered pair (a, b): a's view of b (directed)
pub struct Rel { pub affinity: SPermille, pub trust: Permille, pub familiarity: Permille,
                 pub kinds: RelKinds /*bitflags: KIN, PARTNER, EX_PARTNER, FRIEND, RIVAL, EMPLOYER, MENTOR*/,
                 pub last_contact: SimTime }

pub struct RelGraph {
    out: FxHashMap<PersonId, SmallVec<[(PersonId, RelSlot); 16]>>,  // adjacency, sorted by PersonId
    data: Vec<Rel>, free: Vec<RelSlot>,
}
```

- Directed: A may love B while B is indifferent.
- Family kinship is derived from lineage (05 §6), not stored as relationships, except as `KIN` flag for fast filtering.
- **Decay is lazy** like needs: familiarity and affinity drift toward 0 based on time since `last_contact`, computed on read.
- **Capacity limit** per person (default 48 outgoing, inspired by Dunbar-like limits; pack-configurable). Evict the weakest non-kin relationship.
- On death, outgoing edges are dropped; incoming edges are kept as memory references until evicted (people remember the dead).

## 3. Households

```rust
pub struct Household { pub members: SmallVec<[PersonId; 8]>, pub head: Option<PersonId>, pub home: Option<LocationKey>,
                       pub budget: Money, pub culture: CultureAgg, pub founded: SimTime, pub lineage_name: NameId }
```

- The basic economic and child-rearing unit. Children belong to a household; adults may found new ones on partnership (pack rule: patrilocal, matrilocal, neolocal).
- Household budget: members contribute income per pack rule; spending happens at `WorldTick(Monthly)` in a household allocation step (strategy-weighted: food first, then children, savings, status goods).
- **Dynasty / house**: a named lineage spanning households (`DynastyKey`), tracked for the chronicle and for status-oriented packs. MVP3.

## 4. Economy (deliberately simple)

The goal is pressure and inequality, not an accurate market simulation.

- **Resources**: pack-defined (`food`, `wood`, `goods`, `credits`). Locations hold stocks; production actions add, consumption removes.
- **Money**: integer `Money`. Wages per role come from pack config scaled by settlement prosperity.
- **Prices**: per settlement, adjusted monthly with a damped supply/demand rule: `price *= 1 + k·(demand - supply)/max(supply,1)`, clamped per step. Stocks below need trigger shortage storylets.
- **Jobs**: roles with slot counts per location (`blacksmith: 1 per smithy`). Assignment on coming of age and yearly: by inheritance (children of role holders get priority, scaled by strategy `loyalty`), skill, and availability.
- **Subsistence floor**: in pre-modern packs, households with land produce food directly; famine when harvest fails (seasonal `WorldTick`, harvest yield randomness from `WorldGen`/`Director` streams).

## 5. Inheritance

Pack rule set (`inheritance.toml`):

```toml
mode = "partible"        # partible (split among children) | primogeniture | ultimogeniture | spouse_first | state
gender_rule = "any"      # any | male_preference | female_preference
include_debts = true
estate_tax = 0.0
```

- Executed at death (05 §2). Emits `Inherited { from, to, amounts }`.
- Inheritance mode interacts with strategy evolution (primogeniture makes `risk`/migration attractive for younger children). This interaction is intentional.

## 6. Factions (MVP3)

- Groups beyond households: guilds, religions, gangs, corporations, noble houses. Pack-defined types with membership rules, ranks, shared culture, resources and relations to other factions (`FactionRel` with stance).
- Faction goals use the same goal/planner system as persons, executed by the faction leader's actions.
- Enemies and conflicts (the user's "any enemy types" requirement) are modeled as factions or outsider groups with hostile stance plus storylets that generate raids, crime, competition or war. The engine has no hard-coded combat; conflict resolution is a pack-defined contest (`contest.toml`: compare weighted stats + RNG → outcome tiers → effects).

## 7. Migration

- Persons with high `risk` and low success, or households in shortage, may take a `migrate` action to another settlement (MVP3 with multiple settlements).
- Outsiders can arrive via storylets (immigrants, refugees, invaders), generated with the pack's founder distributions, injecting genetic and cultural novelty (prevents stagnation, see 08 §5).
