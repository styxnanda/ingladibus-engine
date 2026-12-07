//! Utility-AI decisions (docs/04 §3-4): considerations through response curves, a
//! compensation factor, goal and nudge bonuses, and a weighted pick among the near-best.

use ie_content::{Behavior, Curve};
use ie_protocol::{CauseRef, ExplainView, OptionTrace};
use ie_types::rng::{Purpose, stream};
use ie_types::{DAY, PersonId};

use crate::dist::{below, chance, unit};
use crate::model::{Activity, GOAL_CAP};
use crate::sim::{Simulation, salt};

const TAG_DECIDE: u64 = 0xB0;
const TAG_CAND: u64 = 0xB1;
const TAG_COURT: u64 = 0xB2;
/// Options within this share of the best score are all candidates.
const NEAR_BEST: f64 = 0.85;
/// Score bonus for an action that serves one of the person's goals.
const GOAL_BONUS: f64 = 0.25;
/// Score bonus for an action the player suggested.
const NUDGE_BONUS: f64 = 20.0;
/// Most targets considered for one decision.
const MAX_TARGETS: usize = 6;
/// Most explained options kept in a trace.
const TRACE_OPTIONS: usize = 8;

fn curve_value(c: &Curve, x: f64) -> f64 {
    let v = match c {
        Curve::Linear { slope, offset } => slope * x + offset,
        Curve::Quadratic { exp, slope, offset } => {
            let mut p = 1.0;
            for _ in 0..*exp {
                p *= x;
            }
            slope * p + offset
        }
        Curve::Logistic { k, mid } => 1.0 / (1.0 + libm::exp(-k * (x - mid))),
        Curve::Step { at, lo, hi } => {
            if x >= *at {
                *hi
            } else {
                *lo
            }
        }
        Curve::Piecewise(points) => {
            let mut out = points.last().map_or(0.0, |p| p.1);
            if let Some(first) = points.first()
                && x <= first.0
            {
                out = first.1;
            } else {
                for w in points.windows(2) {
                    if x >= w[0].0 && x <= w[1].0 {
                        let span = w[1].0 - w[0].0;
                        out = if span <= 0.0 {
                            w[1].1
                        } else {
                            w[0].1 + (w[1].1 - w[0].1) * (x - w[0].0) / span
                        };
                        break;
                    }
                }
            }
            out
        }
    };
    v.clamp(0.0, 1.0)
}

/// One scored (action, target) pair.
struct Scored {
    action: u16,
    target: Option<PersonId>,
    score: f64,
    bonus: f64,
    factors: Vec<(String, i32, i32)>,
}

impl Simulation {
    pub(crate) fn on_decide(&mut self, id: PersonId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        if p.decide_due != Some(self.now) {
            return;
        }
        if let Some(act) = p.activity {
            self.complete_action(id, act);
        }
        if !self.persons.contains_key(&id) {
            return;
        }
        self.choose_action(id);
    }

    // ---- candidates ------------------------------------------------------------------

    /// People `id` could aim a social action at: the household, known faces, and a few
    /// strangers drawn at random from the same place.
    fn candidates(&self, id: PersonId) -> Vec<PersonId> {
        let Some(p) = self.persons.get(&id) else {
            return Vec::new();
        };
        let mut out: Vec<PersonId> = Vec::with_capacity(MAX_TARGETS + 4);
        let mut rng = stream(self.seed, Purpose::Decision, id.0, salt(self.now, TAG_CAND));
        if let Some(h) = self.households.get(&p.household) {
            for m in h.members.iter().filter(|m| **m != id).take(3) {
                out.push(*m);
            }
        }
        if !p.rels.is_empty() {
            for _ in 0..1 {
                let k = usize::try_from(below(&mut rng, p.rels.len() as u64)).unwrap_or(0);
                if let Some(r) = p.rels.get(k)
                    && !out.contains(&r.other)
                {
                    out.push(r.other);
                }
            }
        }
        let top = self.next_person.max(2);
        let mut found = 0;
        for _ in 0..24 {
            if found >= 2 {
                break;
            }
            let pick = PersonId(1 + below(&mut rng, top - 1));
            if let Some((qid, q)) = self.persons.range(pick..).next()
                && *qid != id
                && q.location == p.location
                && !out.contains(qid)
            {
                out.push(*qid);
                found += 1;
            }
        }
        out
    }

    // ---- scoring ---------------------------------------------------------------------

    fn goal_bonuses(&mut self, id: PersonId) -> Vec<f64> {
        let content = self.content.clone();
        let mut bonus = vec![0.0; content.actions.len()];
        let goals = self
            .persons
            .get(&id)
            .map(|p| p.goals.clone())
            .unwrap_or_default();
        for g in goals {
            let Some(def) = content.goals.get(usize::from(g)) else {
                continue;
            };
            for m in &def.methods {
                if self.run_bool(&m.when, Some(id), None, None) {
                    for a in &m.actions {
                        if let Some(b) = bonus.get_mut(*a) {
                            *b += GOAL_BONUS;
                        }
                    }
                    break;
                }
            }
        }
        bonus
    }

    /// Score one action for one target. Returns `None` if it is unavailable or cannot beat
    /// `floor` (considerations only ever lower the product, so we can stop early).
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn score_one(
        &mut self,
        id: PersonId,
        ai: usize,
        target: Option<PersonId>,
        bonus: f64,
        floor: f64,
        explain: bool,
        from: usize,
        mut prod: f64,
        mut factors: Vec<(String, i32, i32)>,
    ) -> Option<(f64, Vec<(String, i32, i32)>)> {
        let content = self.content.clone();
        let def = content.actions.get(ai)?;
        if let Some(req) = &def.requires
            && !self.run_bool(req, Some(id), target, None)
        {
            return None;
        }
        let n = def.considerations.len().max(1) as f64;
        let comp = 1.0 - 1.0 / n;
        for c in def.considerations.iter().skip(from) {
            let raw = (self.run_num(&c.input, id, target) as f64 / 1000.0).clamp(0.0, 1.0);
            let mut out = curve_value(&c.curve, raw);
            if (c.weight - 1.0).abs() > 1e-9 {
                out = libm::pow(out, c.weight);
            }
            let adj = out + (1.0 - out) * comp * out;
            prod *= adj;
            if explain {
                factors.push((
                    c.label.clone(),
                    (raw * 1000.0).round() as i32,
                    (out * 1000.0).round() as i32,
                ));
            }
            if !explain && prod * (1.0 + bonus) < floor {
                return None;
            }
        }
        Some((prod * (1.0 + bonus), factors))
    }

    /// Score every option for a person. With `explain` the factors of each are kept.
    fn score_options(&mut self, id: PersonId, explain: bool) -> Vec<Scored> {
        let content = self.content.clone();
        let lk = self.lookup.clone();
        let bonuses = self.goal_bonuses(id);
        let nudge = self.persons.get(&id).and_then(|p| p.nudge);
        let mut cands: Option<Vec<PersonId>> = None;
        let mut out: Vec<Scored> = Vec::new();
        let mut best = 0.0f64;
        // Untargeted actions first: they set the bar targeted ones must clear.
        let mut order: Vec<usize> = (0..content.actions.len()).collect();
        order.sort_by_key(|i| (content.actions[*i].targeted, *i));
        for ai in order {
            let def = &content.actions[ai];
            let aix = u16::try_from(ai).unwrap_or(0);
            let mut bonus = bonuses.get(ai).copied().unwrap_or(0.0);
            if let Some((na, _)) = nudge
                && na == aix
            {
                bonus += NUDGE_BONUS;
            }
            let floor = best * NEAR_BEST * 0.5;
            if def.targeted {
                // The target-free prefix decides whether looking for targets is worthwhile.
                let split = lk.first_target_cons.get(ai).copied().unwrap_or(0);
                let mut prefix = def.weight;
                let mut pf: Vec<(String, i32, i32)> = Vec::new();
                if split > 0 {
                    let n = def.considerations.len().max(1) as f64;
                    let comp = 1.0 - 1.0 / n;
                    for c in def.considerations.iter().take(split) {
                        let raw =
                            (self.run_num(&c.input, id, None) as f64 / 1000.0).clamp(0.0, 1.0);
                        let v = curve_value(&c.curve, raw);
                        prefix *= v + (1.0 - v) * comp * v;
                        if explain {
                            pf.push((
                                c.label.clone(),
                                (raw * 1000.0).round() as i32,
                                (v * 1000.0).round() as i32,
                            ));
                        }
                    }
                }
                if !explain && prefix * (1.0 + bonus) < floor {
                    continue;
                }
                let list = cands.get_or_insert_with(|| self.candidates(id)).clone();
                for t in list {
                    let nudge_t = nudge.is_some_and(|(na, nt)| na == aix && nt == Some(t));
                    let b = bonus + if nudge_t { NUDGE_BONUS } else { 0.0 };
                    if let Some((score, factors)) = self.score_one(
                        id,
                        ai,
                        Some(t),
                        b,
                        floor,
                        explain,
                        split,
                        prefix,
                        pf.clone(),
                    ) && score > 0.0
                    {
                        best = best.max(score);
                        out.push(Scored {
                            action: aix,
                            target: Some(t),
                            score,
                            bonus: b,
                            factors,
                        });
                    }
                }
            } else if let Some((score, factors)) = self.score_one(
                id,
                ai,
                None,
                bonus,
                floor,
                explain,
                0,
                def.weight,
                Vec::new(),
            ) && score > 0.0
            {
                best = best.max(score);
                out.push(Scored {
                    action: aix,
                    target: None,
                    score,
                    bonus,
                    factors,
                });
            }
        }
        out
    }

    fn choose_action(&mut self, id: PersonId) {
        let explain = self.watched.contains(&id);
        let mut options = self.score_options(id, explain);
        let content = self.content.clone();
        let now = self.now;
        // Best first, ties by action then target so the order never depends on hashing.
        options.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.action.cmp(&b.action))
                .then(a.target.cmp(&b.target))
        });
        let mut rng = stream(self.seed, Purpose::Decision, id.0, salt(now, TAG_DECIDE));
        let mut chosen = None;
        let mut roll = 0.0;
        if let Some(top) = options.first() {
            let floor = top.score * NEAR_BEST;
            let pool: Vec<usize> = options
                .iter()
                .enumerate()
                .take_while(|(_, o)| o.score >= floor)
                .map(|(i, _)| i)
                .collect();
            let total: f64 = pool.iter().map(|i| options[*i].score).sum();
            roll = unit(&mut rng);
            let mut acc = 0.0;
            let mut pick = pool[0];
            for i in &pool {
                acc += options[*i].score / total;
                if roll < acc {
                    pick = *i;
                    break;
                }
            }
            chosen = Some(pick);
        }
        let (action, target) = chosen.map_or((None, None), |i| {
            (Some(options[i].action), options[i].target)
        });
        if explain {
            let view = ExplainView {
                person: self.row(id).unwrap_or(ie_protocol::PersonRow {
                    id,
                    given: ie_types::NameId(0),
                    family: ie_types::NameId(0),
                    sex: ie_protocol::Sex::Female,
                    age_years: 0,
                    stage: ie_types::StageId(0),
                    alive: true,
                    partner: None,
                    generation: 0,
                }),
                time: now,
                recomputed: false,
                options: options.iter().take(TRACE_OPTIONS).map(trace_of).collect(),
                chosen,
                roll: (roll * 1000.0) as u32,
            };
            self.traces.insert(id, view);
        }
        let duration = action
            .and_then(|a| content.actions.get(usize::from(a)))
            .map_or(DAY, |d| d.duration.max(1));
        let end = now.saturating_add(duration);
        if let Some(p) = self.persons.get_mut(&id) {
            p.nudge = None;
            p.activity = action.map(|a| Activity {
                action: a,
                target,
                started: now,
                ends: end,
            });
        }
        self.schedule_decide(id, end);
    }

    /// What this person would do right now, explained (for people nobody is watching).
    pub(crate) fn explain_now(&mut self, id: PersonId) -> Option<ExplainView> {
        if let Some(t) = self.traces.get(&id) {
            return Some(t.clone());
        }
        let row = self.row(id)?;
        if !self.persons.contains_key(&id) {
            return None;
        }
        let mut options = self.score_options(id, true);
        options.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.action.cmp(&b.action))
                .then(a.target.cmp(&b.target))
        });
        let current = self.persons.get(&id).and_then(|p| p.activity);
        let chosen = current.and_then(|a| {
            options
                .iter()
                .position(|o| o.action == a.action && o.target == a.target)
        });
        Some(ExplainView {
            person: row,
            time: self.now,
            recomputed: true,
            options: options.iter().take(TRACE_OPTIONS).map(trace_of).collect(),
            chosen: chosen.filter(|c| *c < TRACE_OPTIONS),
            roll: 0,
        })
    }

    // ---- finishing an action ---------------------------------------------------------

    fn complete_action(&mut self, id: PersonId, act: Activity) {
        let content = self.content.clone();
        let Some(def) = content.actions.get(usize::from(act.action)) else {
            return;
        };
        for (n, delta) in &def.need_effects {
            let v = i64::from(self.need_value(id, *n)) + i64::from(*delta);
            self.set_need(id, *n, v);
        }
        let target = act.target.filter(|t| self.persons.contains_key(t));
        match def.behavior {
            Behavior::None => {}
            Behavior::Work => self.finish_work(id, act),
            Behavior::Socialize => {
                if let Some(t) = target {
                    self.finish_socialize(id, t);
                }
            }
            Behavior::Court => {
                if let Some(t) = target {
                    self.finish_court(id, t, act.action);
                }
            }
            Behavior::Travel => {
                let from = self.persons.get(&id).map(|p| p.location);
                if let Some(from) = from
                    && let Some(to) = self.random_other_place(id, from)
                {
                    self.ctx_causes = vec![CauseRef::Action(act.action)];
                    self.relocate(id, to);
                    self.ctx_causes.clear();
                }
            }
            Behavior::Care => self.finish_care(id),
        }
        for e in &def.effects {
            self.run_effect(e, Some(id), target, None);
        }
        if let Some(p) = self.persons.get_mut(&id) {
            p.activity = None;
        }
    }

    fn finish_work(&mut self, id: PersonId, act: Activity) {
        let content = self.content.clone();
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        let Some(role) = p.occupation.and_then(|r| content.roles.get(usize::from(r))) else {
            return;
        };
        let days = i64::try_from(act.ends.saturating_since(act.started) / DAY).unwrap_or(0);
        let prosperity = self
            .places
            .get(usize::from(p.location.0))
            .map_or(1000, |pl| i64::from(pl.prosperity));
        let skill = i64::from(p.skill);
        let pay = role.wage * days * prosperity / 1000 * (1000 + skill / 2) / 1000;
        if let Some(p) = self.persons.get_mut(&id) {
            p.money.0 = p.money.0.saturating_add(pay);
            p.skill = u16::try_from((i32::from(p.skill) + 12).min(1000)).unwrap_or(1000);
        }
    }

    fn finish_socialize(&mut self, id: PersonId, t: PersonId) {
        let Some((a, b)) = self.persons.get(&id).zip(self.persons.get(&t)) else {
            return;
        };
        if a.location != b.location {
            return;
        }
        // Kindred temperaments warm to each other, opposed ones grate.
        let n = a.traits.len().min(b.traits.len()).max(1) as i32;
        let diff: i32 = a
            .traits
            .iter()
            .zip(&b.traits)
            .map(|(x, y)| i32::from(x.abs_diff(*y)))
            .sum::<i32>()
            / n;
        let mood = 330 - diff;
        let (a_aff, b_aff) = (mood * 3 / 5, mood * 3 / 5);
        self.bump_rel(id, t, a_aff, 60, if mood > 0 { 25 } else { -15 });
        self.bump_rel(t, id, b_aff, 60, if mood > 0 { 25 } else { -15 });
    }

    fn finish_court(&mut self, id: PersonId, t: PersonId, action: u16) {
        let content = self.content.clone();
        let c = &content.courtship;
        let ok = |s: &Simulation, x: PersonId| {
            s.persons.get(&x).is_some_and(|p| {
                p.partner.is_none() && content.stage(p.stage).is_some_and(|s| s.can_court)
            })
        };
        if !ok(self, id) || !ok(self, t) {
            return;
        }
        let fwd = self.run_num(&content.attraction, id, Some(t));
        let back = self.run_num(&content.attraction, t, Some(id));
        let min = i64::from(c.min_attraction);
        self.bump_rel(id, t, 60 + fwd as i32 / 20, 80, 20);
        self.bump_rel(t, id, 60 + back as i32 / 20, 80, 20);
        if fwd < min || back < min {
            return;
        }
        let taboo = (c.taboo_kinship * f64::from(crate::sim::KINSHIP_ONE)).round() as u32;
        if self.kinship(id, t) >= taboo.max(1) {
            return;
        }
        let p = c.success * (fwd as f64 / 1000.0) * (back as f64 / 1000.0);
        let mut rng = stream(self.seed, Purpose::Mating, id.0, salt(self.now, TAG_COURT));
        if chance(&mut rng, p) {
            let mut causes = vec![CauseRef::Action(action)];
            if self.rel_of(id, t).is_some_and(|r| r.affinity > 400)
                && self.rel_of(t, id).is_some_and(|r| r.affinity > 400)
            {
                causes.push(CauseRef::Affinity);
            }
            self.partner_up(id, t, causes);
        }
    }

    fn finish_care(&mut self, id: PersonId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        let kids: Vec<PersonId> = p
            .children
            .iter()
            .copied()
            .filter(|c| {
                self.persons.get(c).is_some_and(|ch| {
                    ch.household == p.household && self.age_years_at(ch.born, self.now) < 5
                })
            })
            .collect();
        for k in kids {
            if let Some(ch) = self.persons.get(&k) {
                let h = (ch.health + 15).min(ch.max_health);
                self.set_health(k, h);
            }
        }
    }

    // ---- goals -----------------------------------------------------------------------

    /// Drop goals that are met and take up the most attractive new one, if there is room.
    pub(crate) fn review_goals(&mut self, id: PersonId) {
        let content = self.content.clone();
        if content.goals.is_empty() {
            return;
        }
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        let (age, current) = (self.now.saturating_since(p.born), p.goals.clone());
        let mut keep: Vec<u16> = Vec::new();
        for g in current {
            let done = content
                .goals
                .get(usize::from(g))
                .is_none_or(|d| self.run_bool(&d.satisfied, Some(id), None, None));
            if !done {
                keep.push(g);
            }
        }
        if keep.len() < GOAL_CAP {
            let mut best: Option<(i64, u16)> = None;
            for (i, d) in content.goals.iter().enumerate() {
                let Ok(gi) = u16::try_from(i) else { break };
                if keep.contains(&gi) || age < d.min_age {
                    continue;
                }
                if self.run_bool(&d.satisfied, Some(id), None, None) {
                    continue;
                }
                let want = self.run_num(&d.desirability, id, None);
                if want >= 400 && best.is_none_or(|(w, _)| want > w) {
                    best = Some((want, gi));
                }
            }
            if let Some((_, g)) = best {
                keep.push(g);
            }
        }
        if let Some(p) = self.persons.get_mut(&id) {
            p.goals = keep;
        }
    }
}

fn trace_of(o: &Scored) -> OptionTrace {
    OptionTrace {
        action: o.action,
        target: o.target,
        score: (o.score * 1000.0).round().clamp(0.0, 1_000_000.0) as u32,
        factors: o.factors.clone(),
        bonus: (o.bonus * 1000.0).round() as i32,
    }
}
