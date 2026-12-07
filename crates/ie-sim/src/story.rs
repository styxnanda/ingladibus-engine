//! Storylets, the director and player commands (docs/08 §4-5).
//!
//! Storylets are content-defined events. Timers wake them at a coarse grain and a cheap
//! hash roll decides who they happen to, so the cost follows the population, not the days.

use ie_content::{EventTrigger, Metric, Scope, StoryletDef, Trigger};
use ie_protocol::{CauseRef, Command, EventKind, ParticipantRole};
use ie_types::rng::{Purpose, roll, stream};
use ie_types::{DAY, LocationId, PersonId};

use crate::dist::{below, unit};
use crate::model::{Pending, SimEvent};
use crate::sim::{Simulation, salt};

const TAG_CHOICE: u64 = 0xC0;
const TAG_DIRECTOR: u64 = 0xC1;
const TAG_PICK: u64 = 0xC2;
/// Reasons the director gives for acting (index into `text.director.<n>`).
const REASON_TOO_QUIET: u8 = 0;
const REASON_TOO_TENSE: u8 = 1;
const REASON_CHECK_BASE: u8 = 2;
/// Deepest chain of storylets started by storylets.
const MAX_DEPTH: u8 = 3;

impl Simulation {
    /// How often a periodic storylet's timer wakes.
    pub(crate) fn storylet_tick_len(&self, def: &StoryletDef) -> u64 {
        let tpy = self.tpy();
        if !def.months.is_empty() {
            return tpy / 12;
        }
        let quarter = tpy / 4;
        if def.period > quarter {
            quarter
        } else {
            def.period.max(DAY)
        }
    }

    fn month_of(&self) -> u16 {
        self.content.calendar.date(self.now).month
    }

    fn cooled(&self, def: u16, a: Option<PersonId>, cooldown: u64) -> bool {
        cooldown == 0
            || a.and_then(|a| self.persons.get(&a)).is_none_or(|p| {
                p.fired
                    .iter()
                    .all(|(d, t)| *d != def || self.now.saturating_since(*t) >= cooldown)
            })
    }

    /// A storylet's chance this wake-up: its weight, scaled by the wake interval.
    fn chance_of(
        &mut self,
        def: &StoryletDef,
        a: Option<PersonId>,
        b: Option<PersonId>,
        place: Option<LocationId>,
        tick: u64,
    ) -> f64 {
        let w = match &def.weight {
            Some(p) => self.run_num_at(p, a, b, place) as f64 / 1000.0,
            None => 1.0,
        };
        let scale = if def.months.is_empty() && def.period > 0 && def.trigger == Trigger::Periodic {
            tick as f64 / def.period as f64
        } else {
            1.0
        };
        (w * scale).clamp(0.0, 1.0)
    }

    pub(crate) fn on_storylet_tick(&mut self, di: u16) {
        let content = self.content.clone();
        let Some(def) = content.storylets.get(usize::from(di)) else {
            return;
        };
        let tick = self.storylet_tick_len(def);
        self.schedule(self.now.saturating_add(tick), SimEvent::StoryletTick(di));
        if !def.months.is_empty() && !def.months.contains(&self.month_of()) {
            return;
        }
        let now = self.now.0;
        let seed = self.seed;
        match def.scope {
            Scope::World | Scope::Settlement => {
                let places: Vec<u16> = if def.scope == Scope::World {
                    vec![0]
                } else {
                    (0..u16::try_from(self.places.len()).unwrap_or(0)).collect()
                };
                for l in places {
                    let loc = LocationId(l);
                    if def.cooldown > 0
                        && self.place_fired.iter().any(|(d, pl, t)| {
                            *d == di && *pl == l && now.saturating_sub(*t) < def.cooldown
                        })
                    {
                        continue;
                    }
                    if let Some(req) = &def.requires
                        && !self.run_bool(req, None, None, Some(loc))
                    {
                        continue;
                    }
                    let p = self.chance_of(def, None, None, Some(loc), tick);
                    if roll(
                        seed,
                        Purpose::Storylet,
                        (u64::from(di) << 16) | u64::from(l),
                        now,
                    ) < p
                    {
                        self.fire_storylet(di, None, None, loc);
                    }
                }
            }
            Scope::Household => {
                let heads: Vec<PersonId> = self
                    .households
                    .keys()
                    .filter_map(|h| self.head_of(*h))
                    .collect();
                for a in heads {
                    self.maybe_fire(di, def, Some(a), None, tick);
                }
            }
            Scope::Person => {
                let ids: Vec<PersonId> = self.persons.keys().copied().collect();
                for a in ids {
                    self.maybe_fire(di, def, Some(a), None, tick);
                }
            }
            Scope::Pair => {
                let ids: Vec<PersonId> = self.persons.keys().copied().collect();
                for a in ids {
                    for b in self.pair_candidates(a) {
                        self.maybe_fire(di, def, Some(a), Some(b), tick);
                        if !self.persons.contains_key(&a) {
                            break;
                        }
                    }
                }
            }
        }
    }

    fn head_of(&self, hh: ie_types::HouseholdId) -> Option<PersonId> {
        let coa = self.content.coming_of_age_age();
        self.households
            .get(&hh)?
            .members
            .iter()
            .filter_map(|m| self.persons.get(m))
            .filter(|p| self.now.saturating_since(p.born) >= coa)
            .min_by_key(|p| (p.born, p.id))
            .map(|p| p.id)
    }

    /// Two people `a` might have a storyline with this wake-up: someone they know and
    /// someone they merely share a town with.
    fn pair_candidates(&self, a: PersonId) -> Vec<PersonId> {
        let Some(p) = self.persons.get(&a) else {
            return Vec::new();
        };
        let mut rng = stream(self.seed, Purpose::Storylet, a.0, salt(self.now, TAG_PICK));
        let mut out = Vec::with_capacity(2);
        if !p.rels.is_empty() {
            let k = usize::try_from(below(&mut rng, p.rels.len() as u64)).unwrap_or(0);
            if let Some(r) = p.rels.get(k) {
                out.push(r.other);
            }
        }
        let top = self.next_person.max(2);
        for _ in 0..8 {
            let pick = PersonId(1 + below(&mut rng, top - 1));
            if let Some((qid, q)) = self.persons.range(pick..).next()
                && *qid != a
                && q.location == p.location
                && !out.contains(qid)
            {
                out.push(*qid);
                break;
            }
        }
        out
    }

    fn maybe_fire(
        &mut self,
        di: u16,
        def: &StoryletDef,
        a: Option<PersonId>,
        b: Option<PersonId>,
        tick: u64,
    ) {
        let Some(pa) = a else { return };
        // The chance never exceeds `cap` (weights are clamped to 0..=1), so a roll above it
        // can stop here without running any expression. This is the hot path of the sim.
        let cap = if def.months.is_empty() && def.period > 0 && def.trigger == Trigger::Periodic {
            tick as f64 / def.period as f64
        } else {
            1.0
        };
        let entity = (u64::from(di) << 40) ^ pa.0 ^ b.map_or(0, |b| b.0 << 20);
        let u = roll(self.seed, Purpose::Storylet, entity, self.now.0);
        if u >= cap {
            return;
        }
        if !self.cooled(di, a, def.cooldown) {
            return;
        }
        let place = self.persons.get(&pa).map(|p| p.location);
        if let Some(req) = &def.requires
            && !self.run_bool(req, a, b, None)
        {
            return;
        }
        let p = self.chance_of(def, a, b, None, tick);
        if u < p {
            self.fire_storylet(di, a, b, place.unwrap_or(LocationId(0)));
        }
    }

    /// Run the storylets that listen for an event. `a` is the event's subject (it may be
    /// dead), `b` the other party.
    pub(crate) fn fire_on_event(
        &mut self,
        trigger: EventTrigger,
        a: PersonId,
        b: Option<PersonId>,
    ) {
        if self.depth >= MAX_DEPTH {
            return;
        }
        let content = self.content.clone();
        for (i, def) in content.storylets.iter().enumerate() {
            if def.trigger != Trigger::OnEvent || def.on != Some(trigger) {
                continue;
            }
            let Ok(di) = u16::try_from(i) else { break };
            if !self.cooled(di, Some(a), def.cooldown) {
                continue;
            }
            let place = self
                .persons
                .get(&a)
                .or_else(|| b.and_then(|b| self.persons.get(&b)))
                .map_or(LocationId(0), |p| p.location);
            if let Some(req) = &def.requires
                && !self.run_bool(req, Some(a), b, None)
            {
                continue;
            }
            let p = self.chance_of(def, Some(a), b, None, 0);
            let entity = (u64::from(di) << 40) ^ a.0 ^ b.map_or(0, |b| b.0 << 20);
            if roll(self.seed, Purpose::Storylet, entity, self.now.0) < p {
                self.depth += 1;
                self.fire_storylet(di, Some(a), b, place);
                self.depth -= 1;
            }
        }
    }

    pub(crate) fn spawn_storylet(
        &mut self,
        def: u16,
        days: u64,
        a: Option<PersonId>,
        b: Option<PersonId>,
    ) {
        let at = self.now.saturating_add(days.saturating_mul(DAY));
        self.schedule(at, SimEvent::Spawn { def, a, b });
    }

    pub(crate) fn on_spawn(&mut self, di: u16, a: Option<PersonId>, b: Option<PersonId>) {
        let content = self.content.clone();
        let Some(def) = content.storylets.get(usize::from(di)) else {
            return;
        };
        if let Some(req) = &def.requires
            && !self.run_bool(req, a, b, None)
        {
            return;
        }
        let place = a
            .and_then(|a| self.persons.get(&a))
            .map_or(LocationId(0), |p| p.location);
        self.fire_storylet(di, a, b, place);
    }

    /// Start a storylet. With choices and a player-controlled party, it waits for the
    /// player; otherwise the deciding person picks by utility.
    pub(crate) fn fire_storylet(
        &mut self,
        di: u16,
        a: Option<PersonId>,
        b: Option<PersonId>,
        place: LocationId,
    ) {
        let content = self.content.clone();
        let Some(def) = content.storylets.get(usize::from(di)) else {
            return;
        };
        let instance = self.next_instance;
        self.next_instance += 1;
        if !def.choices.is_empty()
            && let Some(poss) = self.possessed
            && (a == Some(poss) || b == Some(poss))
            && let Some(chooser) = a
        {
            self.pending.push(Pending {
                instance,
                def: di,
                a: chooser,
                b,
                place,
            });
            return;
        }
        self.run_storylet(di, instance, a, b, place, None);
    }

    fn run_storylet(
        &mut self,
        di: u16,
        instance: u64,
        a: Option<PersonId>,
        b: Option<PersonId>,
        place: LocationId,
        forced: Option<usize>,
    ) {
        let content = self.content.clone();
        let Some(def) = content.storylets.get(usize::from(di)) else {
            return;
        };
        let now = self.now;
        // Bookkeeping first: cooldowns, tension, the event itself.
        if let Some(pa) = a.and_then(|a| self.persons.get_mut(&a)) {
            pa.fired.retain(|(d, _)| *d != di);
            pa.fired.push((di, now));
        } else if a.is_none() {
            let keep = 12 * self.tpy();
            self.place_fired.retain(|(d, pl, t)| {
                !(*d == di && *pl == place.0) && now.0.saturating_sub(*t) < keep
            });
            self.place_fired.push((di, place.0, now.0));
        }
        self.director.tension = (self.director.tension + def.tension).clamp(0, 100);
        self.stats.total_storylets += 1;
        let importance = def.chronicle.as_ref().map_or(5, |(i, _)| *i);
        if importance >= 50 {
            self.director.notable.push(now.0);
        }
        let mut who = Vec::new();
        if let Some(a) = a {
            who.push((a, ParticipantRole::Actor));
        }
        if let Some(b) = b {
            who.push((b, ParticipantRole::Target));
        }
        let saved = std::mem::take(&mut self.ctx_causes);
        self.ctx_causes = vec![CauseRef::Storylet(di)];
        let eid = self.emit(
            importance,
            EventKind::Storylet {
                def: di,
                instance,
                place,
            },
            &who,
        );
        self.ctx_causes.push(CauseRef::Event(eid));
        if let Some(a) = a {
            self.note_cause(a, CauseRef::Storylet(di));
        }
        for e in &def.effects {
            self.run_effect(e, a, b, Some(place));
        }
        if !def.choices.is_empty() {
            let pick = forced.or_else(|| self.pick_choice(di, a, b));
            if let Some(c) = pick.and_then(|i| def.choices.get(i)) {
                for e in &c.effects {
                    self.run_effect(e, a, b, Some(place));
                }
            }
        }
        self.ctx_causes = saved;
    }

    /// An NPC's pick among a storylet's options: the best few by utility, weighted.
    fn pick_choice(&mut self, di: u16, a: Option<PersonId>, b: Option<PersonId>) -> Option<usize> {
        let content = self.content.clone();
        let def = content.storylets.get(usize::from(di))?;
        let who = a?;
        let scores: Vec<f64> = def
            .choices
            .iter()
            .map(|c| (self.run_num(&c.utility, who, b) as f64 / 1000.0).max(0.001))
            .collect();
        let best = scores.iter().copied().fold(0.0, f64::max);
        let pool: Vec<usize> = (0..scores.len())
            .filter(|i| scores[*i] >= best * 0.85)
            .collect();
        let total: f64 = pool.iter().map(|i| scores[*i]).sum();
        let mut rng = stream(
            self.seed,
            Purpose::Storylet,
            who.0,
            salt(self.now, TAG_CHOICE),
        );
        let r = unit(&mut rng) * total;
        let mut acc = 0.0;
        for i in &pool {
            acc += scores[*i];
            if r < acc {
                return Some(*i);
            }
        }
        pool.last().copied()
    }

    // ---- the director ----------------------------------------------------------------

    fn metric(&self, m: Metric) -> Option<f64> {
        match m {
            Metric::PopulationGrowth10y => {
                let h = &self.director.pop_history;
                if h.len() < 11 {
                    return None;
                }
                let then = f64::from(*h.first()?).max(1.0);
                Some((self.persons.len() as f64 - then) / then)
            }
            Metric::GiniWealth => {
                let mut v: Vec<i64> = self.persons.values().map(|p| p.money.0.max(0)).collect();
                if v.len() < 20 {
                    return None;
                }
                v.sort_unstable();
                let n = v.len() as f64;
                let total: f64 = v.iter().map(|x| *x as f64).sum();
                if total <= 0.0 {
                    return Some(0.0);
                }
                let weighted: f64 = v
                    .iter()
                    .enumerate()
                    .map(|(i, x)| (i as f64 + 1.0) * *x as f64)
                    .sum();
                Some((2.0 * weighted) / (n * total) - (n + 1.0) / n)
            }
            Metric::NotableEvents5y => {
                let start = self
                    .content
                    .calendar
                    .year_start(self.content.setup.start_year);
                if self.now.saturating_since(start) < 5 * self.tpy() {
                    return None;
                }
                let horizon = self.now.0.saturating_sub(5 * self.tpy());
                Some(
                    self.director
                        .notable
                        .iter()
                        .filter(|t| **t >= horizon)
                        .count() as f64,
                )
            }
        }
    }

    pub(crate) fn on_director_tick(&mut self) {
        let content = self.content.clone();
        let d = &content.director;
        self.schedule(
            self.now.saturating_add(d.tick.max(1)),
            SimEvent::DirectorTick,
        );
        let horizon = self.now.0.saturating_sub(5 * self.tpy());
        self.director.notable.retain(|t| *t >= horizon);
        let (now, keep) = (self.now.0, 3 * self.tpy());
        self.director
            .picked
            .retain(|(_, t)| now.saturating_sub(*t) < keep);
        self.director.tension = (self.director.tension - d.decay.round() as i32).max(0);
        let phase =
            2.0 * std::f64::consts::PI * (self.now.0 as f64) / (d.wave_period.max(1) as f64);
        let target = d.base + d.wave_amplitude * libm::sin(phase);
        let mut rng = stream(
            self.seed,
            Purpose::Director,
            0,
            salt(self.now, TAG_DIRECTOR),
        );

        let mut choice: Option<(u16, u8)> = None;
        for (ci, chk) in d.checks.iter().enumerate() {
            let Some(v) = self.metric(chk.metric) else {
                continue;
            };
            let hit = chk.below.is_some_and(|b| v < b) || chk.above.is_some_and(|a| v > a);
            if hit
                && let Some(s) = self.director_pick(&mut rng, |def| {
                    def.tags.iter().any(|t| chk.inject_tags.contains(t))
                })
            {
                choice = Some((
                    s,
                    REASON_CHECK_BASE.saturating_add(u8::try_from(ci).unwrap_or(0)),
                ));
                break;
            }
        }
        if choice.is_none() {
            let t = f64::from(self.director.tension);
            if t < target - 10.0 && unit(&mut rng) < ((target - t) / 60.0).clamp(0.0, 0.6) {
                if let Some(s) = self.director_pick(&mut rng, |def| def.tension > 0) {
                    choice = Some((s, REASON_TOO_QUIET));
                }
            } else if t > target + 25.0
                && let Some(s) = self.director_pick(&mut rng, |def| def.tension < 0)
            {
                choice = Some((s, REASON_TOO_TENSE));
            }
        }
        if let Some((s, reason)) = choice {
            let helping = content
                .storylets
                .get(usize::from(s))
                .is_some_and(|x| x.tension < 0);
            let place = self.director_place(&mut rng, helping);
            self.director.picked.push((s, self.now.0));
            self.emit(
                30,
                EventKind::DirectorIntervened {
                    reason,
                    storylet: s,
                },
                &[],
            );
            self.fire_storylet(s, None, None, place);
        }
    }

    /// A director storylet satisfying `want`, avoiding ones used lately.
    fn director_pick(
        &self,
        rng: &mut ie_types::rng::ChaCha8Rng,
        want: impl Fn(&StoryletDef) -> bool,
    ) -> Option<u16> {
        let content = &self.content;
        let fresh: Vec<u16> = content
            .storylets
            .iter()
            .enumerate()
            .filter(|(i, def)| {
                def.trigger == Trigger::Director
                    && want(def)
                    && u16::try_from(*i)
                        .is_ok_and(|i| !self.director.picked.iter().any(|(d, _)| *d == i))
            })
            .filter_map(|(i, _)| u16::try_from(i).ok())
            .collect();
        let any: Vec<u16> = content
            .storylets
            .iter()
            .enumerate()
            .filter(|(_, def)| def.trigger == Trigger::Director && want(def))
            .filter_map(|(i, _)| u16::try_from(i).ok())
            .collect();
        let pool = if fresh.is_empty() { any } else { fresh };
        if pool.is_empty() {
            return None;
        }
        pool.get(usize::try_from(below(rng, pool.len() as u64)).unwrap_or(0))
            .copied()
    }

    /// Where the director acts: help goes to the hungriest place, trouble to a random one
    /// weighted by population.
    fn director_place(&self, rng: &mut ie_types::rng::ChaCha8Rng, helping: bool) -> LocationId {
        if helping {
            let best = self
                .places
                .iter()
                .enumerate()
                .min_by_key(|(i, p)| {
                    (
                        p.food / i64::from(self.pop.get(*i).copied().unwrap_or(0) + 1),
                        *i,
                    )
                })
                .map_or(0, |(i, _)| i);
            return LocationId(u16::try_from(best).unwrap_or(0));
        }
        let total: u64 = self.pop.iter().map(|p| u64::from(*p) + 1).sum();
        let mut r = below(rng, total.max(1));
        for (i, p) in self.pop.iter().enumerate() {
            let w = u64::from(*p) + 1;
            if r < w {
                return LocationId(u16::try_from(i).unwrap_or(0));
            }
            r -= w;
        }
        LocationId(0)
    }

    // ---- commands --------------------------------------------------------------------

    /// Apply a command that changes the world. Clock and session commands are the host's.
    pub fn apply(&mut self, cmd: &Command) {
        match cmd {
            Command::Watch(id) => {
                if self.persons.contains_key(id) {
                    self.watched.insert(*id);
                }
            }
            Command::Unwatch(id) => {
                self.watched.remove(id);
                self.traces.remove(id);
            }
            Command::Possess(who) => {
                self.possessed = who.filter(|w| self.persons.contains_key(w));
                if who.is_some() && self.possessed.is_none() {
                    self.reject(1);
                }
                if let Some(w) = self.possessed {
                    self.watched.insert(w);
                }
            }
            Command::ChooseStoryletOption { instance, choice } => {
                let Some(pos) = self.pending.iter().position(|p| p.instance == *instance) else {
                    self.reject(2);
                    return;
                };
                let p = self.pending[pos];
                let n = self
                    .content
                    .storylets
                    .get(usize::from(p.def))
                    .map_or(0, |d| d.choices.len());
                if usize::from(*choice) >= n {
                    self.reject(3);
                    return;
                }
                self.pending.remove(pos);
                self.run_storylet(
                    p.def,
                    p.instance,
                    Some(p.a),
                    p.b,
                    p.place,
                    Some(usize::from(*choice)),
                );
            }
            Command::Nudge {
                person,
                action,
                target,
            } => {
                let ok = usize::from(*action) < self.content.actions.len();
                match self.persons.get_mut(person) {
                    Some(p) if ok => {
                        p.nudge = Some((*action, *target));
                        self.note_cause(*person, CauseRef::Player);
                    }
                    _ => self.reject(4),
                }
            }
            _ => {}
        }
    }

    fn reject(&mut self, reason: u8) {
        self.emit(5, EventKind::CommandRejected { reason }, &[]);
    }

    /// True while a possessed person has a storylet choice waiting.
    #[must_use]
    pub fn awaiting_choice(&self) -> bool {
        !self.pending.is_empty()
    }
}
