# 09 — Protocol and clients

`ie-protocol` is the contract between the simulation and every client (terminal now, graphics later, possibly network later). It contains only plain serde data types and depends only on `ie-types`.

## 1. Commands (client → sim)

```rust
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Command {
    // Clock
    Pause, Resume, SetSpeed(Speed), StepFor(SimDuration), StepToNextNotable { min_importance: u8 },
    // Session
    Save { slot: String }, Quit, SetWorldName(String),
    ConcludeStory,                            // ends the protagonist's story (world continues); offers the Tales verdict
    // Observation (affects only what views/traces are produced; journaled but state-neutral)
    Watch(PersonId), Unwatch(PersonId), Follow(Option<PersonId>),
    // Player influence (pack decides which are allowed and their cost)
    Possess(Option<PersonId>),                // play as a person
    ChooseStoryletOption { instance: StoryletInstanceId, choice: ChoiceId },
    Nudge { person: PersonId, action: ActionId, target: Option<PersonId> }, // suggest; adds utility bonus
    Intervene { power: PowerId, target: EntityRef, params: Params },          // pack-defined "god powers"
}
pub enum Speed { X1, X10, X100, X1000, Max }
```

- Clock and session commands are handled by `ie-host` and do not change world state (but `StepFor` etc. are still journaled for exact replay of player sessions).
- Player-influence commands go into the sim through `Simulation::apply` and are validated against pack rules. Invalid commands return `CommandRejected { reason }` as a domain event.

## 2. Domain events (sim → clients, logs, chronicle)

```rust
pub struct DomainEvent { pub id: EventId /*monotonic*/, pub time: SimTime, pub importance: u8,
                         pub kind: EventKind, pub causes: SmallVec<[CauseRef; 3]>,
                         pub participants: SmallVec<[(PersonId, ParticipantRole); 4]> }   // used by Tales attribution
pub enum EventKind {
    Born { child: PersonId, mother: Option<PersonId>, father: Option<PersonId>, at: LocationKey },
    Died { person: PersonId, cause: CauseId, age_years: u16 },
    ComingOfAge { person: PersonId },
    Partnered { a: PersonId, b: PersonId, kind: PartnershipKindId },
    Separated { a: PersonId, b: PersonId, reason: CauseId },
    Moved { person: PersonId, from: LocationKey, to: LocationKey },
    ActionStarted { person: PersonId, action: ActionId, target: Option<PersonId> },   // importance low
    StoryletFired { storylet: StoryletId, instance: StoryletInstanceId, roles: SmallVec<[(RoleId, EntityRef); 3]> },
    StoryletChoice { instance: StoryletInstanceId, chooser: PersonId, choice: ChoiceId },
    Inherited { from: PersonId, to: PersonId, money: Money },
    StrategyRevised { person: PersonId, model: Option<PersonId>, magnitude: Permille },
    RoleChanged { person: PersonId, role: Option<RoleId> },
    DirectorIntervened { reason: DirectorReasonId, storylet: StoryletId },
    CommandRejected { reason: RejectReason },
    Custom { def: ContentEventId, params: Params },
}
```

- `id` and `time` are stable across replays (determinism), so clients and the chronicle can reference events by ID.
- `participants` lists every person involved with a role (`Actor`, `Target`, `Witness`, `Beneficiary`, `Victim`). The `event_participants` table indexes it, and Tales uses it for attribution (`15-tales.md` §6.2).
- Low-importance events (`ActionStarted`) are emitted only for watched/focus persons to keep volume sane.

## 3. Views (subscriptions)

Clients declare what they are looking at; the sim publishes only that.

```rust
pub enum ViewRequest {
    Clock,                                         // time, calendar date, speed, effective speed, paused
    Summary,                                       // population, births/deaths this year, notable stats
    Location { key: LocationKey, depth: u8 },      // occupants, sublocations, resources
    PersonCard(PersonId),                          // identity, stage, needs, traits, activity, partner, household
    PersonDetail(PersonId),                        // + relationships, memory, beliefs, strategy, goals
    FamilyTree { root: PersonId, up: u8, down: u8 },
    Explain(PersonId),                             // last DecisionTrace or recomputed (04 §5)
    Culture { scope: ScopeRef },                   // axis means, variance, trends
    Chronicle { from: Option<EventId>, filter: ChronicleFilter, limit: u16 },   // served by ie-persist
    Search { query: String, limit: u16 },          // name search over living + historical
    Stats { metric: MetricId, from: SimTime, to: SimTime, buckets: u16 },
}
pub struct ViewSet { pub tick: SimTime, pub version: u64, pub views: Vec<(ViewKey, View)> }
```

- The host rebuilds subscribed views after each `advance` (or when subscriptions change while paused). Cost is proportional to what's on screen, not to world size.
- History-heavy views (`Chronicle`, `Stats`, historical persons) are answered from `ie-persist` (SQLite) by the host, not from the live world.

## 4. Terminal client (`ie-tui`)

### Layout (80×25 minimum, scales up)

```
╔═ Ingladibus ═ Hamlet of Sukamaju ══════════ Y132 Autumn D14 08:00 ═ ▶▶ x100 (eff. x100) ═╗
║ [W]orld  [P]eople  [F]amily  [C]ulture  [H]istory  [S]tats                               ║
╠══════════════════════════════╦══════════════════════════════════════════════════════════╣
║ LOCATIONS                    ║ PERSON: Ratna Wiryo (34, adult, farmer)                  ║
║ ▸ Sukamaju                   ║ Needs   hunger ▓▓▓░░░░  energy ▓▓▓▓▓░░  stress ▓▓░░░░░  ║
║   ├ Market (12)              ║ Doing   Work field (3h left)                             ║
║   ├ Fields (31)              ║ Partner Budi Santoso   Children 4 (1 dead)               ║
║   └ Temple (4)               ║ Strategy wealth ███▌ family ██████ risk █▌ status ██     ║
║                              ║ [?] Why?  [T] Tree  [M] Memory  [R] Relationships        ║
╠══════════════════════════════╩══════════════════════════════════════════════════════════╣
║ Y132-08-14 06:10  Ayu Santoso was born to Ratna Wiryo and Budi Santoso                   ║
║ Y132-08-13 22:40  Old Karta (71) died of old age, leaving 3 children and 14 grandchildren ║
╚═ Space:pause  1-5:speed  .:step day  >:next event  /:search  Tab:focus  ?:help  q:quit ═╝
```

### Screens
| Key | Screen | Contents |
|---|---|---|
| W | World | Location tree, occupants, resources, settlement stats |
| P | People | Sortable/filterable list (age, wealth, success, lineage), person panel |
| F | Family | Collapsible family tree (living in color, dead dimmed with †), jump to person |
| C | Culture | Strategy axis bars per scope with trend arrows; strategy lineages (MVP3) |
| H | History | Chronicle with filters (importance, person, lineage, type); legend pages |
| S | Stats | Sparklines: population, births/deaths, wealth gini, culture means |
| ? | Explain | "Why?" panel: options, factor contributions, chosen option, RNG roll |

### Keys
`Space` pause/resume · `1..5` speed (x1, x10, x100, x1000, max) · `.` step 1 day · `,` step 1 hour · `>` step to next notable event · `/` search · `Tab` cycle panel focus · `Enter` open · `Esc` back · `f` follow person · `w` watch · `:` command line (`:save`, `:branch`, `:tales`, `:quit`) · `B` branch from current moment (MVP3) · `q` quit (asks to save). No Ctrl/Alt/F-key/Cmd shortcuts, for portability (see `16-cross-platform.md` §4).

### Rendering rules
- Render loop at ~30 FPS (`crossterm::event::poll` with 33 ms timeout), reading `ArcSwap<ViewSet>`; render only when the view version changed or input arrived.
- DOS palette: 16 ANSI colors, box-drawing characters; pack `assets.toml` maps tags to glyphs/colors (`"hamlet:farmer" = { glyph = "♣", fg = "green" }`).
- Logging goes to a file (`tracing-appender`), never to the terminal.
- Restore terminal state on panic (install a panic hook that calls `ratatui::restore()`).
- Windows: test in Windows Terminal and classic conhost; crossterm handles both.

## 5. Future graphics clients

A graphics client is "just another client" that compiles against `ie-protocol`:

| Engine | Integration path |
|---|---|
| **Bevy** | Same process: link `ie-host`, run the sim thread, read `ViewSet` into Bevy resources each frame. Most natural fit for a Rust core. |
| **Godot 4** | GDExtension via `godot-rust` (`gdext`) wrapping `ie-host`; or out-of-process via the network transport below. |
| **Unity** | Out-of-process (simplest), or a C ABI wrapper (`ie-ffi` crate with `#[no_mangle] extern "C"` functions, cbindgen header) loaded as a native plugin. |

Out-of-process transport (post-MVP3, design now): `ie-server` binary exposing the protocol over a local TCP or named pipe with length-prefixed `postcard` frames (or JSON for debugging). Same `Command`/`ViewRequest`/`ViewSet`/`DomainEvent` types. This also enables a remote terminal client and spectator mode.

Graphics-specific concerns are client-side only:
- **Interpolation**: the sim publishes at irregular intervals; the client interpolates positions/animations between `ViewSet` versions using `tick`.
- **Culling**: subscribe only to locations near the camera.
- **Assets**: pack `assets.toml` gets per-client sections (`[tui]`, `[sprites]`, `[models]`), keyed by tags and defs.
