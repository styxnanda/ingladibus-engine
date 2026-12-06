//! The simulation: world state, the `advance` loop and the lifecycle systems (docs/03, docs/05).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ie_content::{ContentDb, Residence};
use ie_protocol::{DeathCause, DomainEvent, EventId, EventKind, Participant, ParticipantRole, Sex};
use ie_types::rng::{Purpose, stream};
use ie_types::{HouseholdId, LocationId, Money, NameId, PersonId, SimTime, StageId};

use crate::dist::{below, chance, index, unit};
use crate::genetics::{express_traits, founder_genome, has_condition, inherit_genome};
use crate::model::{HistoricalPerson, Household, Person, SimError, SimEvent, Stats, WorldSnapshot};
use crate::mortality::{dominant_cause, sample_death_years};
use crate::scheduler::{AdvanceResult, Budget, EventQueue};

/// Fixed-point scale of kinship coefficients: `65536` is 1.0.
pub const KINSHIP_ONE: u32 = 65_536;

/// Genome, traits, family name and generation of a parent.
type ParentInfo = (Vec<(u16, u16)>, Vec<u16>, NameId, u32);

const TAG_DEATH: u64 = 1;
const TAG_COURT: u64 = 2;
const TAG_CONCEPTION: u64 = 3;
const TAG_BIRTH: u64 = 4;
const TAG_FOUNDER: u64 = 5;
const TAG_CHILD: u64 = 6;
const TAG_BIRTHDAY: u64 = 7;

/// The deterministic world (docs/01 §4).
#[derive(Clone, Debug)]
pub struct Simulation {
    pub(crate) content: Arc<ContentDb>,
    pub(crate) seed: u64,
    pub(crate) now: SimTime,
    pub(crate) queue: EventQueue<SimEvent>,
    pub(crate) persons: BTreeMap<PersonId, Person>,
    pub(crate) dead: BTreeMap<PersonId, HistoricalPerson>,
    pub(crate) households: BTreeMap<HouseholdId, Household>,
    pub(crate) next_person: u64,
    pub(crate) next_household: u32,
    pub(crate) next_event: u64,
    pub(crate) stats: Stats,
    pub(crate) events: Vec<DomainEvent>,
}

fn salt(now: SimTime, tag: u64) -> u64 {
    now.0.wrapping_shl(8) | tag
}

impl Simulation {
    /// Build a world from the pack's setup: founders, households, first events.
    pub fn new(content: Arc<ContentDb>, seed: u64) -> Result<Self, SimError> {
        let setup = content.setup.clone();
        let start = content.calendar.year_start(setup.start_year);
        let mut sim = Simulation {
            content: Arc::clone(&content),
            seed,
            now: start,
            queue: EventQueue::new(),
            persons: BTreeMap::new(),
            dead: BTreeMap::new(),
            households: BTreeMap::new(),
            next_person: 1,
            next_household: 1,
            next_event: 1,
            stats: Stats::default(),
            events: Vec::new(),
        };
        let locations = content.locations.len().max(1);
        for h in 0..setup.households {
            let id = HouseholdId(sim.next_household);
            sim.next_household += 1;
            let home =
                LocationId(u16::try_from(usize::try_from(h).unwrap_or(0) % locations).unwrap_or(0));
            sim.households.insert(
                id,
                Household {
                    members: BTreeSet::new(),
                    home,
                },
            );
        }
        for i in 0..setup.founder_count {
            sim.create_founder(i);
        }
        let tpy = content.calendar.ticks_per_year();
        sim.queue
            .schedule(start.saturating_add(tpy), SimEvent::YearEnd);
        Ok(sim)
    }

    // ---- accessors -------------------------------------------------------------------

    /// Current simulation time: the last fully processed timestamp.
    #[must_use]
    pub fn now(&self) -> SimTime {
        self.now
    }

    /// The root seed.
    #[must_use]
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The content this world runs on.
    #[must_use]
    pub fn content(&self) -> &Arc<ContentDb> {
        &self.content
    }

    /// Living people.
    pub fn living(&self) -> impl Iterator<Item = &Person> {
        self.persons.values()
    }

    /// Dead people (compact records).
    pub fn dead(&self) -> impl Iterator<Item = &HistoricalPerson> {
        self.dead.values()
    }

    /// A living person.
    #[must_use]
    pub fn person(&self, id: PersonId) -> Option<&Person> {
        self.persons.get(&id)
    }

    /// A dead person.
    #[must_use]
    pub fn historical(&self, id: PersonId) -> Option<&HistoricalPerson> {
        self.dead.get(&id)
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// The id the next domain event will get.
    #[must_use]
    pub fn next_event_id(&self) -> u64 {
        self.next_event
    }

    /// Number of households.
    #[must_use]
    pub fn household_count(&self) -> usize {
        self.households.len()
    }

    /// Take the domain events produced since the last call.
    pub fn drain_events(&mut self) -> Vec<DomainEvent> {
        std::mem::take(&mut self.events)
    }

    pub(crate) fn tpy(&self) -> u64 {
        self.content.calendar.ticks_per_year()
    }

    pub(crate) fn age_years_at(&self, born: SimTime, at: SimTime) -> u32 {
        u32::try_from(at.saturating_since(born) / self.tpy()).unwrap_or(u32::MAX)
    }

    // ---- the advance loop -------------------------------------------------------------

    /// Process every event with time `<= until`, never stopping inside a timestamp. Returns
    /// early between timestamps if `budget` says so (docs/03 §2).
    pub fn advance(&mut self, until: SimTime, budget: &mut dyn Budget) -> AdvanceResult {
        while let Some(t) = self.queue.peek_time() {
            if t > until {
                self.now = until.max(self.now);
                return AdvanceResult::ReachedTarget;
            }
            self.now = t;
            while self.queue.peek_time() == Some(t) {
                if let Some(ev) = self.queue.pop() {
                    self.dispatch(ev.event);
                }
            }
            if budget.exhausted() {
                return AdvanceResult::BudgetExhausted;
            }
        }
        self.now = self.now.max(until);
        AdvanceResult::ReachedTarget
    }

    fn dispatch(&mut self, ev: SimEvent) {
        match ev {
            SimEvent::Birthday(id) => self.on_birthday(id),
            SimEvent::HealthCheck(id) => self.on_health_check(id),
            SimEvent::Courtship(id) => self.on_courtship(id),
            SimEvent::Conception(id) => self.on_conception(id),
            SimEvent::Birth(id) => self.on_birth(id),
            SimEvent::YearEnd => {
                self.stats.births_year = 0;
                self.stats.deaths_year = 0;
                let next = self.now.saturating_add(self.tpy());
                self.queue.schedule(next, SimEvent::YearEnd);
            }
        }
    }

    fn schedule(&mut self, time: SimTime, ev: SimEvent) {
        self.queue.schedule(time.max(self.now), ev);
    }

    fn schedule_courtship(&mut self, id: PersonId, at: SimTime) {
        let at = at.max(self.now);
        if let Some(p) = self.persons.get_mut(&id) {
            p.courtship_due = Some(at);
            self.queue.schedule(at, SimEvent::Courtship(id));
        }
    }

    fn schedule_conception(&mut self, id: PersonId, at: SimTime) {
        let at = at.max(self.now);
        if let Some(p) = self.persons.get_mut(&id) {
            p.conception_due = Some(at);
            self.queue.schedule(at, SimEvent::Conception(id));
        }
    }

    // ---- events out -------------------------------------------------------------------

    fn participant(&self, id: PersonId, role: ParticipantRole) -> Option<Participant> {
        let (given, family) = match (self.persons.get(&id), self.dead.get(&id)) {
            (Some(p), _) => (p.given, p.family),
            (None, Some(h)) => (h.given, h.family),
            (None, None) => return None,
        };
        Some(Participant {
            person: id,
            role,
            given,
            family,
        })
    }

    fn emit(&mut self, importance: u8, kind: EventKind, who: &[(PersonId, ParticipantRole)]) {
        let participants: Vec<Participant> = who
            .iter()
            .filter_map(|(id, role)| self.participant(*id, *role))
            .collect();
        let id = EventId(self.next_event);
        self.next_event += 1;
        self.events.push(DomainEvent {
            id,
            time: self.now,
            importance,
            kind,
            participants,
        });
    }

    // ---- people -----------------------------------------------------------------------

    fn hazard_mult(&self, health: u16, frailty: u16) -> f64 {
        let m = &self.content.mortality;
        let base = 1.0 + f64::from(frailty) / 1000.0 * m.frailty_mult;
        if health < 300 {
            base * m.low_health_mult
        } else {
            base
        }
    }

    /// Sample when a person dies, given they are alive at `now` with this `born`.
    fn sample_death(&self, id: PersonId, born: SimTime, health: u16, frailty: u16) -> SimTime {
        let tpy = self.tpy() as f64;
        let from_years = self.now.saturating_since(born) as f64 / tpy;
        let mut rng = stream(
            self.seed,
            Purpose::Mortality,
            id.0,
            salt(self.now, TAG_DEATH),
        );
        let u = 1.0 - unit(&mut rng);
        let years = sample_death_years(
            &self.content.mortality,
            tpy,
            from_years,
            self.hazard_mult(health, frailty),
            u,
        );
        let at = born.0.saturating_add((years * tpy).ceil() as u64);
        SimTime(at.max(self.now.0 + 1))
    }

    fn create_founder(&mut self, index_: u32) {
        let content = Arc::clone(&self.content);
        let setup = &content.setup;
        let id = PersonId(self.next_person);
        self.next_person += 1;
        let mut rng = stream(self.seed, Purpose::WorldGen, id.0, TAG_FOUNDER);
        let sex = if index_.is_multiple_of(2) {
            Sex::Female
        } else {
            Sex::Male
        };
        let span = setup.founder_max_age.saturating_sub(setup.founder_min_age);
        let age = setup.founder_min_age + below(&mut rng, span + 1);
        let born = SimTime(self.now.0.saturating_sub(age));
        let given_list = if sex == Sex::Female {
            &content.names.given_female
        } else {
            &content.names.given_male
        };
        let given = given_list[index(&mut rng, given_list.len())];
        let family = content.names.family[index(&mut rng, content.names.family.len())];
        let genome = founder_genome(&content, &mut rng);
        let traits = express_traits(&content, &genome, &[], &mut rng);
        let health = if has_condition(&content, &genome) {
            250
        } else {
            1000
        };
        // Founders are dealt out in female/male pairs so every household starts mixed.
        let hh = HouseholdId(1 + (index_ / 2) % setup.households.max(1));
        let (home, hh) = match self.households.get(&hh) {
            Some(h) => (h.home, hh),
            None => (LocationId(0), hh),
        };
        let stage = content.stage_for_age(age);
        let death_at = self.sample_death(id, born, health, 0);
        let person = Person {
            id,
            given,
            family,
            sex,
            born,
            generation: 0,
            mother: None,
            father: None,
            children: Vec::new(),
            genome,
            traits,
            health,
            frailty: 0,
            death_at,
            stage,
            partner: None,
            partner_since: SimTime::ZERO,
            pregnant_until: None,
            pregnancy_father: None,
            courtship_due: None,
            conception_due: None,
            household: hh,
            location: home,
            money: Money(setup.money),
        };
        self.persons.insert(id, person);
        if let Some(h) = self.households.get_mut(&hh) {
            h.members.insert(id);
        }
        self.stats.total_born += 1;
        self.schedule(death_at, SimEvent::HealthCheck(id));
        let tpy = self.tpy();
        let next_birthday = born.0 + (age / tpy + 1) * tpy;
        self.schedule(SimTime(next_birthday), SimEvent::Birthday(id));
        if content.stage(stage).is_some_and(|s| s.can_court) {
            let wait = 1 + below(&mut rng, content.courtship.interval);
            self.schedule_courtship(id, self.now.saturating_add(wait));
        }
    }

    fn on_birthday(&mut self, id: PersonId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        let (born, old_stage, partner) = (p.born, p.stage, p.partner);
        let new_stage = self.content.stage_for_age(self.now.saturating_since(born));
        let next = self.now.saturating_add(self.tpy());
        self.schedule(next, SimEvent::Birthday(id));
        if new_stage == old_stage {
            return;
        }
        if let Some(p) = self.persons.get_mut(&id) {
            p.stage = new_stage;
        }
        let (was_courting, now_courting, adult) = {
            let c = &self.content;
            (
                c.stage(old_stage).is_some_and(|s| s.can_court),
                c.stage(new_stage).is_some_and(|s| s.can_court),
                c.stage(new_stage).is_some_and(|s| s.coming_of_age),
            )
        };
        if adult {
            self.emit(
                20,
                EventKind::ComingOfAge { person: id },
                &[(id, ParticipantRole::Actor)],
            );
        }
        if now_courting && !was_courting && partner.is_none() {
            let mut rng = stream(
                self.seed,
                Purpose::Mating,
                id.0,
                salt(self.now, TAG_BIRTHDAY),
            );
            let wait = 1 + below(&mut rng, self.content.courtship.interval);
            self.schedule_courtship(id, self.now.saturating_add(wait));
        }
    }

    fn on_health_check(&mut self, id: PersonId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        if p.death_at != self.now {
            return;
        }
        let tpy = self.tpy() as f64;
        let age = self.now.saturating_since(p.born) as f64 / tpy;
        let cause = dominant_cause(&self.content.mortality, tpy, age);
        self.kill(id, cause);
    }

    // ---- kinship ----------------------------------------------------------------------

    fn parents(&self, id: PersonId) -> (Option<PersonId>, Option<PersonId>) {
        match (self.persons.get(&id), self.dead.get(&id)) {
            (Some(p), _) => (p.mother, p.father),
            (None, Some(h)) => (h.mother, h.father),
            (None, None) => (None, None),
        }
    }

    fn phi(&self, a: PersonId, b: PersonId, depth: u8) -> u32 {
        if depth == 0 {
            return 0;
        }
        if a == b {
            let (m, f) = self.parents(a);
            let inbreeding = match (m, f) {
                (Some(m), Some(f)) => self.phi(m, f, depth - 1),
                _ => 0,
            };
            return (KINSHIP_ONE + inbreeding) / 2;
        }
        // Expand the younger one (larger id): parents always have smaller ids.
        let (young, old) = if a > b { (a, b) } else { (b, a) };
        let (m, f) = self.parents(young);
        let mut sum = 0;
        if let Some(m) = m {
            sum += self.phi(m, old, depth - 1);
        }
        if let Some(f) = f {
            sum += self.phi(f, old, depth - 1);
        }
        sum / 2
    }

    /// Kinship coefficient of two people, fixed-point with [`KINSHIP_ONE`] = 1.0, looking back
    /// as many generations as the pack's `kinship_depth`.
    #[must_use]
    pub fn kinship(&self, a: PersonId, b: PersonId) -> u32 {
        self.phi(a, b, self.content.courtship.kinship_depth)
    }

    // ---- courtship --------------------------------------------------------------------

    fn attraction(&self, from: &Person, to: &Person) -> u32 {
        let c = &self.content.courtship;
        let (fa, ta) = (
            i64::from(self.age_years_at(from.born, self.now)),
            i64::from(self.age_years_at(to.born, self.now)),
        );
        let target = if from.sex == Sex::Male {
            i64::from(c.preferred_age_diff)
        } else {
            -i64::from(c.preferred_age_diff)
        };
        let age_term =
            (1000 - (ta - fa - target).abs() * i64::from(c.age_penalty_per_year)).max(0) as u64;
        let n = from.traits.len().min(to.traits.len()).max(1) as u64;
        let diff: u64 = from
            .traits
            .iter()
            .zip(&to.traits)
            .map(|(x, y)| u64::from(x.abs_diff(*y)))
            .sum();
        let trait_term = 1000u64.saturating_sub(diff / n);
        let (wa, wt) = (u64::from(c.weight_age), u64::from(c.weight_traits));
        if wa + wt == 0 {
            return 0;
        }
        u32::try_from((wa * age_term + wt * trait_term) / (wa + wt)).unwrap_or(0)
    }

    fn on_courtship(&mut self, id: PersonId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        if p.courtship_due != Some(self.now) {
            return;
        }
        if p.partner.is_some() || !self.content.stage(p.stage).is_some_and(|s| s.can_court) {
            if let Some(p) = self.persons.get_mut(&id) {
                p.courtship_due = None;
            }
            return;
        }
        let c = self.content.courtship.clone();
        let mut rng = stream(self.seed, Purpose::Mating, id.0, salt(self.now, TAG_COURT));
        // Candidates: opposite sex, free, old enough; attraction must clear the bar both ways.
        let mut cands: Vec<(u32, PersonId)> = Vec::new();
        for q in self.persons.values() {
            if q.id == id
                || q.sex == p.sex
                || q.partner.is_some()
                || !self.content.stage(q.stage).is_some_and(|s| s.can_court)
            {
                continue;
            }
            let (forward, back) = (self.attraction(p, q), self.attraction(q, p));
            if forward >= c.min_attraction && back >= c.min_attraction {
                cands.push((forward, q.id));
            }
        }
        cands.sort_by_key(|(score, qid)| (std::cmp::Reverse(*score), *qid));
        cands.truncate(usize::from(c.top_k));
        let mut chosen: Option<(u32, PersonId)> = None;
        while !cands.is_empty() {
            let total: u64 = cands.iter().map(|(s, _)| u64::from(*s) + 1).sum();
            let mut pick = below(&mut rng, total);
            let mut at = 0;
            for (i, (s, _)) in cands.iter().enumerate() {
                let w = u64::from(*s) + 1;
                if pick < w {
                    at = i;
                    break;
                }
                pick -= w;
            }
            let (score, qid) = cands.remove(at);
            let taboo = (c.taboo_kinship * f64::from(KINSHIP_ONE)).round() as u32;
            if self.kinship(id, qid) < taboo.max(1) {
                chosen = Some((score, qid));
                break;
            }
        }
        let mut partnered = false;
        if let Some((forward, qid)) = chosen {
            let back = self.persons.get(&qid).map_or(0, |q| self.attraction(q, p));
            let p_success = c.success * (f64::from(forward) / 1000.0) * (f64::from(back) / 1000.0);
            if chance(&mut rng, p_success) {
                self.partner_up(id, qid);
                partnered = true;
            }
        }
        if !partnered {
            self.schedule_courtship(id, self.now.saturating_add(c.interval));
        } else if let Some(p) = self.persons.get_mut(&id) {
            p.courtship_due = None;
        }
    }

    fn partner_up(&mut self, a: PersonId, b: PersonId) {
        let now = self.now;
        for (x, y) in [(a, b), (b, a)] {
            if let Some(p) = self.persons.get_mut(&x) {
                p.partner = Some(y);
                p.partner_since = now;
                p.courtship_due = None;
            }
        }
        let (Some(pa), Some(pb)) = (self.persons.get(&a), self.persons.get(&b)) else {
            return;
        };
        let (woman, man) = if pa.sex == Sex::Female {
            (a, b)
        } else {
            (b, a)
        };
        let (mover, host) = match self.content.courtship.residence {
            Residence::Patrilocal => (woman, man),
            Residence::Matrilocal => (man, woman),
        };
        let _ = pb;
        let target_hh = self.persons.get(&host).map(|p| p.household);
        if let Some(hh) = target_hh {
            self.move_with_dependents(mover, hh);
        }
        self.emit(
            40,
            EventKind::Partnered { a, b },
            &[(a, ParticipantRole::Actor), (b, ParticipantRole::Target)],
        );
        let interval = self.content.fertility.check_interval;
        self.schedule_conception(woman, now.saturating_add(interval));
    }

    fn move_with_dependents(&mut self, id: PersonId, hh: HouseholdId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        if p.household == hh {
            return;
        }
        let coa = self.content.coming_of_age_age();
        let dependents: Vec<PersonId> = p
            .children
            .iter()
            .copied()
            .filter(|c| {
                self.persons.get(c).is_some_and(|ch| {
                    self.now.saturating_since(ch.born) < coa && ch.household == p.household
                })
            })
            .collect();
        self.move_to_household(id, hh);
        for d in dependents {
            self.move_to_household(d, hh);
        }
    }

    fn move_to_household(&mut self, id: PersonId, hh: HouseholdId) {
        let Some(home) = self.households.get(&hh).map(|h| h.home) else {
            return;
        };
        let Some(p) = self.persons.get_mut(&id) else {
            return;
        };
        let old = p.household;
        if old == hh {
            return;
        }
        p.household = hh;
        p.location = home;
        self.remove_from_household(id, old);
        if let Some(h) = self.households.get_mut(&hh) {
            h.members.insert(id);
        }
    }

    fn remove_from_household(&mut self, id: PersonId, hh: HouseholdId) {
        let empty = self.households.get_mut(&hh).is_some_and(|h| {
            h.members.remove(&id);
            h.members.is_empty()
        });
        if empty {
            self.households.remove(&hh);
        }
    }

    // ---- conception, birth ------------------------------------------------------------

    fn fertility_at(&self, age: u64) -> f64 {
        let curve = &self.content.fertility.curve;
        let (Some(first), Some(last)) = (curve.first(), curve.last()) else {
            return 0.0;
        };
        if age < first.0 {
            return 0.0;
        }
        if age >= last.0 {
            return last.1;
        }
        for w in curve.windows(2) {
            let ((a0, p0), (a1, p1)) = (w[0], w[1]);
            if age >= a0 && age < a1 {
                return p0 + (p1 - p0) * ((age - a0) as f64 / (a1 - a0) as f64);
            }
        }
        0.0
    }

    fn on_conception(&mut self, id: PersonId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        if p.conception_due != Some(self.now) {
            return;
        }
        let partner_alive = p.partner.is_some_and(|q| self.persons.contains_key(&q));
        if p.sex != Sex::Female || !partner_alive || p.pregnant_until.is_some() {
            if let Some(p) = self.persons.get_mut(&id) {
                p.conception_due = None;
            }
            return;
        }
        let f = self.content.fertility.clone();
        let age = self.now.saturating_since(p.born);
        let past_fertility = f
            .curve
            .last()
            .is_some_and(|(a, prob)| age >= *a && *prob <= 0.0);
        if past_fertility {
            if let Some(p) = self.persons.get_mut(&id) {
                p.conception_due = None;
            }
            return;
        }
        let living_children = p
            .children
            .iter()
            .filter(|c| self.persons.contains_key(c))
            .count();
        let desire = if u32::try_from(living_children).unwrap_or(u32::MAX) >= f.ideal_family_size {
            f.over_ideal_factor
        } else {
            1.0
        };
        let crowding = (1.0 - self.persons.len() as f64 / f64::from(f.carrying_capacity)).max(0.0);
        let prob = self.fertility_at(age) * desire * crowding * (f64::from(p.health) / 1000.0);
        let father = p.partner;
        let mut rng = stream(
            self.seed,
            Purpose::Conception,
            id.0,
            salt(self.now, TAG_CONCEPTION),
        );
        if chance(&mut rng, prob) {
            let due = self.now.saturating_add(f.pregnancy);
            if let Some(p) = self.persons.get_mut(&id) {
                p.pregnant_until = Some(due);
                p.pregnancy_father = father;
                p.conception_due = None;
            }
            self.schedule(due, SimEvent::Birth(id));
        } else {
            self.schedule_conception(id, self.now.saturating_add(f.check_interval));
        }
    }

    fn on_birth(&mut self, id: PersonId) {
        let Some(m) = self.persons.get(&id) else {
            return;
        };
        if m.pregnant_until != Some(self.now) {
            return;
        }
        let father = m.pregnancy_father;
        let frailty_m = m.frailty;
        let f = self.content.fertility.clone();
        let mut rng = stream(
            self.seed,
            Purpose::Conception,
            id.0,
            salt(self.now, TAG_BIRTH),
        );
        let count = if chance(&mut rng, f.twins_chance) {
            2
        } else {
            1
        };
        if let Some(m) = self.persons.get_mut(&id) {
            m.pregnant_until = None;
            m.pregnancy_father = None;
        }
        for _ in 0..count {
            self.make_child(id, father);
        }
        let risk = self.content.mortality.childbirth_risk * (1.0 + f64::from(frailty_m) / 1000.0);
        if chance(&mut rng, risk) {
            self.kill(id, DeathCause::Childbirth);
        } else {
            self.schedule_conception(id, self.now.saturating_add(f.postpartum));
        }
    }

    fn make_child(&mut self, mother_id: PersonId, father_id: Option<PersonId>) {
        let content = Arc::clone(&self.content);
        let Some(mother) = self.persons.get(&mother_id).cloned() else {
            return;
        };
        // The father may have died since conception: his record keeps genes and traits.
        let father: Option<ParentInfo> =
            father_id.and_then(|fid| match (self.persons.get(&fid), self.dead.get(&fid)) {
                (Some(p), _) => Some((p.genome.clone(), p.traits.clone(), p.family, p.generation)),
                (None, Some(h)) => {
                    Some((h.genome.clone(), h.traits.clone(), h.family, h.generation))
                }
                (None, None) => None,
            });
        let id = PersonId(self.next_person);
        self.next_person += 1;
        let mut rng = stream(
            self.seed,
            Purpose::Genetics,
            id.0,
            salt(self.now, TAG_CHILD),
        );
        let sex = if chance(&mut rng, 0.5) {
            Sex::Female
        } else {
            Sex::Male
        };
        let genome = inherit_genome(
            &content,
            &mother.genome,
            father.as_ref().map(|f| f.0.as_slice()),
            &mut rng,
        );
        let mut parent_traits: Vec<&[u16]> = vec![mother.traits.as_slice()];
        if let Some(f) = &father {
            parent_traits.push(f.1.as_slice());
        }
        let traits = express_traits(&content, &genome, &parent_traits, &mut rng);
        let health = if has_condition(&content, &genome) {
            250
        } else {
            1000
        };
        let frailty = match father_id {
            Some(fid) => {
                let phi = self.kinship(mother_id, fid);
                crate::dist::to_permille(
                    f64::from(phi) / f64::from(KINSHIP_ONE)
                        * content.genetics.inbreeding_frailty_scale,
                )
            }
            None => 0,
        };
        let mut naming = stream(self.seed, Purpose::Naming, id.0, salt(self.now, TAG_CHILD));
        let given_list = if sex == Sex::Female {
            &content.names.given_female
        } else {
            &content.names.given_male
        };
        let given = given_list[index(&mut naming, given_list.len())];
        let family = father.as_ref().map_or(mother.family, |f| f.2);
        let generation = father
            .as_ref()
            .map_or(mother.generation, |f| f.3.max(mother.generation))
            + 1;
        let death_at = self.sample_death(id, self.now, health, frailty);
        let child = Person {
            id,
            given,
            family,
            sex,
            born: self.now,
            generation,
            mother: Some(mother_id),
            father: father_id,
            children: Vec::new(),
            genome,
            traits,
            health,
            frailty,
            death_at,
            stage: StageId(0),
            partner: None,
            partner_since: SimTime::ZERO,
            pregnant_until: None,
            pregnancy_father: None,
            courtship_due: None,
            conception_due: None,
            household: mother.household,
            location: mother.location,
            money: Money(0),
        };
        self.persons.insert(id, child);
        if let Some(h) = self.households.get_mut(&mother.household) {
            h.members.insert(id);
        }
        if let Some(m) = self.persons.get_mut(&mother_id) {
            m.children.push(id);
        }
        if let Some(fid) = father_id {
            if let Some(f) = self.persons.get_mut(&fid) {
                f.children.push(id);
            } else if let Some(h) = self.dead.get_mut(&fid) {
                h.children.push(id);
            }
        }
        self.stats.total_born += 1;
        self.stats.births_year += 1;
        self.schedule(death_at, SimEvent::HealthCheck(id));
        let next_birthday = self.now.saturating_add(self.tpy());
        self.schedule(next_birthday, SimEvent::Birthday(id));
        let mut who = vec![
            (id, ParticipantRole::Target),
            (mother_id, ParticipantRole::Actor),
        ];
        if let Some(fid) = father_id {
            who.push((fid, ParticipantRole::Actor));
        }
        self.emit(
            30,
            EventKind::Born {
                child: id,
                mother: Some(mother_id),
                father: father_id,
                at: mother.location,
            },
            &who,
        );
    }

    // ---- death ------------------------------------------------------------------------

    pub(crate) fn kill(&mut self, id: PersonId, cause: DeathCause) {
        let Some(p) = self.persons.remove(&id) else {
            return;
        };
        self.remove_from_household(id, p.household);
        let age_years = u16::try_from(self.age_years_at(p.born, self.now)).unwrap_or(u16::MAX);
        let record = HistoricalPerson {
            id,
            given: p.given,
            family: p.family,
            sex: p.sex,
            born: p.born,
            died: self.now,
            cause,
            generation: p.generation,
            mother: p.mother,
            father: p.father,
            children: p.children.clone(),
            partner: p.partner,
            genome: p.genome.clone(),
            traits: p.traits.clone(),
            health: p.health,
            frailty: p.frailty,
            stage: p.stage,
            location: p.location,
        };
        self.dead.insert(id, record);
        self.stats.total_died += 1;
        self.stats.deaths_year += 1;
        self.emit(
            50,
            EventKind::Died {
                person: id,
                cause,
                age_years,
            },
            &[(id, ParticipantRole::Victim)],
        );

        // Widowed partner may court again after a delay.
        if let Some(q) = p.partner {
            let delay = self.content.courtship.remarry_delay;
            let can_court = self
                .persons
                .get(&q)
                .is_some_and(|x| self.content.stage(x.stage).is_some_and(|s| s.can_court));
            if let Some(x) = self.persons.get_mut(&q) {
                x.partner = None;
            }
            if can_court {
                self.schedule_courtship(q, self.now.saturating_add(delay.max(1)));
            }
        }
        self.inherit(&p);
        self.rehome_orphans(&p);
    }

    /// Partible inheritance: living children share equally; else the partner; else the household's adults.
    fn inherit(&mut self, dead: &Person) {
        if dead.money.0 <= 0 {
            return;
        }
        let mut heirs: Vec<PersonId> = dead
            .children
            .iter()
            .copied()
            .filter(|c| self.persons.contains_key(c))
            .collect();
        if heirs.is_empty() {
            heirs = dead
                .partner
                .into_iter()
                .filter(|q| self.persons.contains_key(q))
                .collect();
        }
        if heirs.is_empty() {
            let coa = self.content.coming_of_age_age();
            if let Some(h) = self.households.get(&dead.household) {
                heirs = h
                    .members
                    .iter()
                    .copied()
                    .filter(|m| {
                        self.persons
                            .get(m)
                            .is_some_and(|x| self.now.saturating_since(x.born) >= coa)
                    })
                    .collect();
            }
        }
        if heirs.is_empty() {
            return;
        }
        let n = i64::try_from(heirs.len()).unwrap_or(1);
        let (share, rest) = (dead.money.0 / n, dead.money.0 % n);
        for (i, h) in heirs.iter().enumerate() {
            let amount = Money(share + if i == 0 { rest } else { 0 });
            if let Some(x) = self.persons.get_mut(h) {
                x.money = x.money.saturating_add(amount);
            }
            self.emit(
                10,
                EventKind::Inherited {
                    from: dead.id,
                    to: *h,
                    money: amount,
                },
                &[
                    (dead.id, ParticipantRole::Actor),
                    (*h, ParticipantRole::Beneficiary),
                ],
            );
        }
    }

    /// Children left without any living parent move in with kin: adult sibling, grandparent,
    /// an adult already in the household, else the smallest household with an adult.
    fn rehome_orphans(&mut self, dead: &Person) {
        let coa = self.content.coming_of_age_age();
        let now = self.now;
        let is_adult = |sim: &Simulation, id: &PersonId| {
            sim.persons
                .get(id)
                .is_some_and(|x| now.saturating_since(x.born) >= coa)
        };
        for &cid in &dead.children {
            let Some(c) = self.persons.get(&cid) else {
                continue;
            };
            if now.saturating_since(c.born) >= coa {
                continue;
            }
            let parents_alive = [c.mother, c.father]
                .into_iter()
                .flatten()
                .any(|p| self.persons.contains_key(&p));
            if parents_alive {
                continue;
            }
            let (child_hh, mother, father) = (c.household, c.mother, c.father);
            let mut siblings: Vec<PersonId> = [mother, father]
                .into_iter()
                .flatten()
                .flat_map(|p| match (self.persons.get(&p), self.dead.get(&p)) {
                    (Some(x), _) => x.children.clone(),
                    (None, Some(h)) => h.children.clone(),
                    (None, None) => Vec::new(),
                })
                .filter(|s| *s != cid && is_adult(self, s))
                .collect();
            siblings.sort();
            siblings.dedup();
            let mut grandparents: Vec<PersonId> = [mother, father]
                .into_iter()
                .flatten()
                .flat_map(|p| {
                    let (m, f) = self.parents(p);
                    [m, f].into_iter().flatten()
                })
                .filter(|g| is_adult(self, g))
                .collect();
            grandparents.sort();
            let in_household = self
                .households
                .get(&child_hh)
                .is_some_and(|h| h.members.iter().any(|m| *m != cid && is_adult(self, m)));
            let target: Option<HouseholdId> = if let Some(s) = siblings.first() {
                self.persons.get(s).map(|x| x.household)
            } else if let Some(g) = grandparents.first() {
                self.persons.get(g).map(|x| x.household)
            } else if in_household {
                None
            } else {
                self.households
                    .iter()
                    .filter(|(hid, h)| {
                        **hid != child_hh && h.members.iter().any(|m| is_adult(self, m))
                    })
                    .min_by_key(|(hid, h)| (h.members.len(), **hid))
                    .map(|(hid, _)| *hid)
            };
            if let Some(t) = target {
                self.move_to_household(cid, t);
            }
        }
    }

    // ---- snapshot ---------------------------------------------------------------------

    /// A complete serializable copy of the world.
    #[must_use]
    pub fn snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            content_hash: self.content.content_hash,
            seed: self.seed,
            now: self.now,
            queue: self.queue.state(),
            persons: self.persons.values().cloned().collect(),
            dead: self.dead.values().cloned().collect(),
            households: self
                .households
                .iter()
                .map(|(k, v)| (*k, v.clone()))
                .collect(),
            next_person: self.next_person,
            next_household: self.next_household,
            next_event: self.next_event,
            stats: self.stats,
        }
    }

    /// Rebuild a world from a snapshot made with the same content.
    pub fn restore(content: Arc<ContentDb>, s: WorldSnapshot) -> Result<Self, SimError> {
        if s.content_hash != content.content_hash {
            return Err(SimError::ContentMismatch);
        }
        let sim = Simulation {
            content,
            seed: s.seed,
            now: s.now,
            queue: EventQueue::from_state(s.queue),
            persons: s.persons.into_iter().map(|p| (p.id, p)).collect(),
            dead: s.dead.into_iter().map(|p| (p.id, p)).collect(),
            households: s.households.into_iter().collect(),
            next_person: s.next_person,
            next_household: s.next_household,
            next_event: s.next_event,
            stats: s.stats,
            events: Vec::new(),
        };
        let problems = sim.check_invariants();
        if let Some(first) = problems.first() {
            return Err(SimError::BadSnapshot(first.clone()));
        }
        Ok(sim)
    }

    /// BLAKE3 over the canonical encoding of the snapshot: equal worlds have equal hashes.
    #[must_use]
    pub fn state_hash(&self) -> [u8; 32] {
        match postcard::to_allocvec(&self.snapshot()) {
            Ok(bytes) => *blake3::hash(&bytes).as_bytes(),
            Err(_) => [0; 32],
        }
    }
}
