//! The bridge between the expression language and the world: [`SimEnv`] answers every
//! builtin of `ie-expr` (docs/08 §3). Reads never change the world; effects go through the
//! same helpers the engine itself uses, so an effect cannot create an inconsistent state.

use std::sync::Arc;

use ie_content::ContentDb;
use ie_expr::{AssignOp, BUILTINS, Builtin, Env, ListRef, ONE, Program, Root, Value, run};
use ie_protocol::DeathCause;
use ie_types::rng::{Purpose, stream};
use ie_types::{LocationId, PersonId, SimTime};

use crate::dist::chance;
use crate::lookup::Lookup;
use crate::sim::{KINSHIP_ONE, Simulation, salt};

/// Who the roots of a program refer to.
pub(crate) struct SimEnv<'a> {
    pub sim: &'a mut Simulation,
    /// `self` or `a`.
    pub a: Option<PersonId>,
    /// `target` or `b`.
    pub b: Option<PersonId>,
    /// The settlement, when it is not the home of `a`.
    pub place: Option<LocationId>,
    it: Option<PersonId>,
    content: Arc<ContentDb>,
    lk: Arc<Lookup>,
}

fn as_person(v: Value) -> Option<PersonId> {
    match v {
        Value::Person(p) => Some(p),
        _ => None,
    }
}

fn num(v: Value) -> i64 {
    match v {
        Value::Num(n) => n,
        Value::Bool(b) => i64::from(b) * ONE,
        _ => 0,
    }
}

fn sym(v: Value) -> Option<u32> {
    match v {
        Value::Sym(s) => Some(s),
        _ => None,
    }
}

fn apply(op: AssignOp, old: i64, value: i64) -> i64 {
    match op {
        AssignOp::Set => value,
        AssignOp::Add => old.saturating_add(value),
        AssignOp::Sub => old.saturating_sub(value),
    }
}

impl<'a> SimEnv<'a> {
    pub(crate) fn new(sim: &'a mut Simulation, a: Option<PersonId>, b: Option<PersonId>) -> Self {
        let (content, lk) = (Arc::clone(&sim.content), Arc::clone(&sim.lookup));
        SimEnv {
            sim,
            a,
            b,
            place: None,
            it: None,
            content,
            lk,
        }
    }

    fn place_of(&self, v: Value) -> Option<LocationId> {
        match v {
            Value::Place(l) => Some(l),
            _ => None,
        }
    }
}

impl Simulation {
    /// Run a program and return its number (fixed-point x1000); booleans read as 0 or 1000.
    pub(crate) fn run_num(&mut self, prog: &Program, a: PersonId, b: Option<PersonId>) -> i64 {
        let mut env = SimEnv::new(self, Some(a), b);
        num(run(prog, &mut env).0)
    }

    /// Run a program for a condition.
    pub(crate) fn run_bool(
        &mut self,
        prog: &Program,
        a: Option<PersonId>,
        b: Option<PersonId>,
        place: Option<LocationId>,
    ) -> bool {
        let mut env = SimEnv::new(self, a, b);
        env.place = place;
        matches!(run(prog, &mut env).0, Value::Bool(true))
    }

    /// Run a program for a number with the settlement bound (storylet weights).
    pub(crate) fn run_num_at(
        &mut self,
        prog: &Program,
        a: Option<PersonId>,
        b: Option<PersonId>,
        place: Option<LocationId>,
    ) -> i64 {
        let mut env = SimEnv::new(self, a, b);
        env.place = place;
        num(run(prog, &mut env).0)
    }

    /// Run an effect program.
    pub(crate) fn run_effect(
        &mut self,
        prog: &Program,
        a: Option<PersonId>,
        b: Option<PersonId>,
        place: Option<LocationId>,
    ) {
        let mut env = SimEnv::new(self, a, b);
        env.place = place;
        let _ = run(prog, &mut env);
    }

    pub(crate) fn kinship_num(&self, a: PersonId, b: PersonId) -> i64 {
        i64::from(self.kinship(a, b)) * ONE / i64::from(KINSHIP_ONE)
    }

    fn eldest_adult(&self, hh: ie_types::HouseholdId) -> Option<PersonId> {
        let coa = self.content.coming_of_age_age();
        let h = self.households.get(&hh)?;
        h.members
            .iter()
            .filter_map(|m| self.persons.get(m))
            .filter(|p| self.now.saturating_since(p.born) >= coa)
            .min_by_key(|p| (p.born, p.id))
            .map(|p| p.id)
    }
}

impl Env for SimEnv<'_> {
    fn root(&mut self, r: Root) -> Value {
        let person = |p: Option<PersonId>| p.map_or(Value::Null, Value::Person);
        match r {
            Root::SelfP | Root::A => person(self.a),
            Root::Target | Root::B => person(self.b),
            Root::It => person(self.it),
            Root::World => Value::World,
            Root::Place => {
                if let Some(l) = self.place {
                    Value::Place(l)
                } else {
                    self.a
                        .and_then(|a| self.sim.persons.get(&a))
                        .map_or(Value::Null, |p| Value::Place(p.location))
                }
            }
            Root::Household => self
                .a
                .and_then(|a| self.sim.persons.get(&a))
                .map_or(Value::Null, |p| Value::Household(p.household)),
        }
    }

    fn set_it(&mut self, p: PersonId) {
        self.it = Some(p);
    }

    #[allow(clippy::too_many_lines)]
    fn call(&mut self, _id: u16, b: &Builtin, recv: Value, args: &[Value]) -> Value {
        let arg = |i: usize| args.get(i).copied().unwrap_or(Value::Null);
        let sim = &mut *self.sim;
        let content: &ContentDb = &self.content;
        let lk: &Lookup = &self.lk;
        match recv {
            Value::Null | Value::World
                if b.recv == ie_expr::Kind::Global || recv == Value::Null =>
            {
                match b.name {
                    "years" => arg(0),
                    "days" => {
                        Value::Num(num(arg(0)) / i64::from(content.calendar.days_per_year().max(1)))
                    }
                    "min" => Value::Num(num(arg(0)).min(num(arg(1)))),
                    "max" => Value::Num(num(arg(0)).max(num(arg(1)))),
                    "abs" => Value::Num(num(arg(0)).abs()),
                    "clamp" => {
                        Value::Num(num(arg(0)).clamp(num(arg(1)), num(arg(1)).max(num(arg(2)))))
                    }
                    "chance" => {
                        let entity = self.a.map_or(0, |p| p.0);
                        let p = num(arg(0)) as f64 / 1000.0;
                        let mut rng = stream(
                            sim.seed,
                            Purpose::Storylet,
                            entity,
                            salt(sim.now, 0xE1).wrapping_add({
                                if sim.draw.0 != sim.now {
                                    sim.draw = (sim.now, 0);
                                }
                                sim.draw.1 += 1;
                                sim.draw.1.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                            }),
                        );
                        Value::Bool(chance(&mut rng, p))
                    }
                    _ => Value::Null,
                }
            }
            Value::Person(pid) => {
                let Some(p) = sim.persons.get(&pid) else {
                    return match b.ret {
                        ie_expr::Kind::Bool => Value::Bool(false),
                        ie_expr::Kind::Num => Value::Num(0),
                        _ => Value::Null,
                    };
                };
                match b.name {
                    "age" => Value::Num(i64::from(sim.age_years_at(p.born, sim.now)) * ONE),
                    "stage" => lk
                        .stage_sym
                        .get(usize::from(p.stage.0))
                        .map_or(Value::Null, |s| Value::Sym(*s)),
                    "sex" => Value::Sym(lk.sex_sym[usize::from(p.sex == ie_protocol::Sex::Male)]),
                    "generation" => Value::Num(i64::from(p.generation) * ONE),
                    "health" => Value::Num(i64::from(p.health)),
                    "frailty" => Value::Num(i64::from(p.frailty)),
                    "money" => Value::Num(p.money.0.saturating_mul(ONE)),
                    "reputation" => Value::Num(i64::from(p.reputation)),
                    "skill" => Value::Num(i64::from(p.skill)),
                    "need" => sym(arg(0))
                        .and_then(|s| Lookup::get(&lk.need, s))
                        .map_or(Value::Num(0), |n| {
                            Value::Num(i64::from(sim.need_value(pid, usize::from(n))))
                        }),
                    "trait" => sym(arg(0))
                        .and_then(|s| Lookup::get(&lk.trait_, s))
                        .and_then(|t| p.traits.get(usize::from(t)))
                        .map_or(Value::Num(0), |v| Value::Num(i64::from(*v))),
                    "has_tag" => Value::Bool(sym(arg(0)).is_some_and(|s| sim.has_tag(pid, s))),
                    "add_tag" => {
                        if let Some(s) = sym(arg(0)) {
                            sim.add_tag(pid, s, num(arg(1)) / ONE);
                        }
                        Value::Null
                    }
                    "remove_tag" => {
                        if let Some(s) = sym(arg(0)) {
                            sim.remove_tag(pid, s);
                        }
                        Value::Null
                    }
                    "occupation" => p
                        .occupation
                        .and_then(|o| lk.role_sym.get(usize::from(o)))
                        .map_or(Value::Null, |s| Value::Sym(*s)),
                    "set_occupation" => {
                        if let Some(r) = sym(arg(0)).and_then(|s| Lookup::get(&lk.role, s)) {
                            sim.set_role(pid, Some(r), true);
                        }
                        Value::Null
                    }
                    "partner" => p.partner.map_or(Value::Null, Value::Person),
                    "single" => Value::Bool(p.partner.is_none()),
                    "pregnant" => Value::Bool(p.pregnant_until.is_some()),
                    "mother" => p.mother.map_or(Value::Null, Value::Person),
                    "father" => p.father.map_or(Value::Null, Value::Person),
                    "children" => Value::List(ListRef { kind: 0, id: pid.0 }),
                    "household" => Value::Household(p.household),
                    "place" => Value::Place(p.location),
                    "rel" => as_person(arg(0)).map_or(Value::Null, |o| Value::Rel(pid, o)),
                    "remembers" => Value::Bool(
                        sym(arg(0)).is_some_and(|s| p.memories.iter().any(|m| m.kind == s)),
                    ),
                    "remembers_about" => Value::Bool(match (sym(arg(0)), as_person(arg(1))) {
                        (Some(s), Some(o)) => {
                            p.memories.iter().any(|m| m.kind == s && m.other == Some(o))
                        }
                        _ => false,
                    }),
                    "memory" => {
                        if let Some(s) = sym(arg(0)) {
                            sim.add_memory(pid, s, None, num(arg(1)), num(arg(2)));
                        }
                        Value::Null
                    }
                    "memory_about" => {
                        if let (Some(s), Some(o)) = (sym(arg(0)), as_person(arg(1))) {
                            sim.add_memory(pid, s, Some(o), num(arg(2)), num(arg(3)));
                        }
                        Value::Null
                    }
                    "goal" => Value::Bool(
                        sym(arg(0))
                            .and_then(|s| Lookup::get(&lk.goal, s))
                            .is_some_and(|g| p.goals.contains(&g)),
                    ),
                    "set_need" | "add_need" => {
                        if let Some(n) = sym(arg(0)).and_then(|s| Lookup::get(&lk.need, s)) {
                            let cur = i64::from(sim.need_value(pid, usize::from(n)));
                            let v = if b.name == "set_need" {
                                num(arg(1))
                            } else {
                                cur + num(arg(1))
                            };
                            sim.set_need(pid, usize::from(n), v);
                        }
                        Value::Null
                    }
                    "kill" => {
                        if let Some(c) = sym(arg(0)).and_then(|s| Lookup::get(&lk.cause, s)) {
                            sim.kill(pid, DeathCause::Custom(c));
                        }
                        Value::Null
                    }
                    "travel_to" => {
                        if let Some(l) = sym(arg(0)).and_then(|s| Lookup::get(&lk.place, s)) {
                            sim.relocate(pid, LocationId(l));
                        }
                        Value::Null
                    }
                    "same_place" => Value::Bool(
                        as_person(arg(0))
                            .and_then(|o| sim.persons.get(&o))
                            .is_some_and(|o| o.location == p.location),
                    ),
                    "kinship" => as_person(arg(0))
                        .map_or(Value::Num(0), |o| Value::Num(sim.kinship_num(pid, o))),
                    "alive" => Value::Bool(true),
                    "employed" => Value::Bool(p.occupation.is_some()),
                    "can_work" => Value::Bool(content.stage(p.stage).is_some_and(|s| s.can_work)),
                    "can_court" => Value::Bool(content.stage(p.stage).is_some_and(|s| s.can_court)),
                    "partner_with" => {
                        if let Some(o) = as_person(arg(0)) {
                            let causes = sim.ctx_causes.clone();
                            sim.partner_up(pid, o, causes);
                        }
                        Value::Null
                    }
                    _ => Value::Null,
                }
            }
            Value::Rel(a, o) => {
                let r = sim.persons.get(&a).and_then(|p| {
                    p.rels
                        .binary_search_by_key(&o, |r| r.other)
                        .ok()
                        .and_then(|i| p.rels.get(i))
                });
                let (aff, trust, fam) = r.map_or((0, 0, 0), |r| {
                    (i64::from(r.affinity), i64::from(r.trust), i64::from(r.fam))
                });
                Value::Num(match b.name {
                    "affinity" => aff,
                    "trust" => trust,
                    _ => fam,
                })
            }
            Value::Household(hh) => match b.name {
                "size" => Value::Num(
                    sim.households
                        .get(&hh)
                        .map_or(0, |h| i64::try_from(h.members.len()).unwrap_or(0))
                        * ONE,
                ),
                "budget" => Value::Num(
                    sim.households
                        .get(&hh)
                        .map_or(0, |h| {
                            h.members
                                .iter()
                                .filter_map(|m| sim.persons.get(m))
                                .map(|p| p.money.0)
                                .sum::<i64>()
                        })
                        .saturating_mul(ONE),
                ),
                "members" => Value::List(ListRef {
                    kind: 1,
                    id: u64::from(hh.0),
                }),
                "head" => sim.eldest_adult(hh).map_or(Value::Null, Value::Person),
                _ => Value::Null,
            },
            Value::Place(l) => {
                let Some(pl) = sim.places.get(usize::from(l.0)) else {
                    return Value::Null;
                };
                match b.name {
                    "population" => Value::Num(
                        i64::from(sim.pop.get(usize::from(l.0)).copied().unwrap_or(0)) * ONE,
                    ),
                    "food" => Value::Num(pl.food.saturating_mul(ONE)),
                    "food_price" => Value::Num(pl.price.saturating_mul(ONE)),
                    "prosperity" => Value::Num(i64::from(pl.prosperity)),
                    "has_modifier" => Value::Bool(sym(arg(0)).is_some_and(|s| sim.place_has(l, s))),
                    "add_modifier" => {
                        if let Some(s) = sym(arg(0)) {
                            sim.place_add_modifier(l, s, num(arg(1)) / ONE);
                        }
                        Value::Null
                    }
                    "persons" => Value::List(ListRef {
                        kind: 2,
                        id: u64::from(l.0),
                    }),
                    "immigrate" => {
                        let n = (num(arg(0)) / ONE).clamp(0, 50);
                        sim.immigrate(l, u32::try_from(n).unwrap_or(0));
                        Value::Null
                    }
                    _ => Value::Null,
                }
            }
            Value::World => {
                let date = content.calendar.date(sim.now);
                match b.name {
                    "year" => Value::Num(i64::from(date.year) * ONE),
                    "month" => Value::Num(i64::from(date.month) * ONE),
                    "season" => {
                        let m = u32::from(date.month.saturating_sub(1));
                        let months = u32::try_from(content.calendar.month_lengths().len())
                            .unwrap_or(12)
                            .max(1);
                        let q = usize::try_from((m * 4 / months).min(3)).unwrap_or(0);
                        Value::Sym(lk.season_sym[q])
                    }
                    "population" => Value::Num(i64::try_from(sim.persons.len()).unwrap_or(0) * ONE),
                    "tension" => Value::Num(i64::from(sim.director.tension) * 10),
                    "persons" => Value::List(ListRef { kind: 3, id: 0 }),
                    "spawn_storylet" => {
                        if let Some(d) = sym(arg(0)).and_then(|s| Lookup::get(&lk.storylet, s)) {
                            let days = (num(arg(1)) / ONE).max(0);
                            sim.spawn_storylet(
                                d,
                                u64::try_from(days).unwrap_or(0),
                                as_person(arg(2)),
                                as_person(arg(3)),
                            );
                        }
                        Value::Null
                    }
                    _ => Value::Null,
                }
            }
            _ => Value::Null,
        }
    }

    fn assign(
        &mut self,
        _id: u16,
        b: &Builtin,
        recv: Value,
        _args: &[Value],
        op: AssignOp,
        value: i64,
    ) {
        let sim = &mut *self.sim;
        match (recv, b.name) {
            (Value::Person(pid), "health") => {
                if let Some(p) = sim.persons.get(&pid) {
                    let v = apply(op, i64::from(p.health), value).clamp(0, 1000);
                    sim.set_health(pid, u16::try_from(v).unwrap_or(0));
                }
            }
            (Value::Person(pid), "money") => {
                if let Some(p) = sim.persons.get_mut(&pid) {
                    p.money.0 = apply(op, p.money.0, value / ONE);
                }
            }
            (Value::Person(pid), "reputation") => {
                if let Some(p) = sim.persons.get_mut(&pid) {
                    let v = apply(op, i64::from(p.reputation), value).clamp(-1000, 1000);
                    p.reputation = i16::try_from(v).unwrap_or(0);
                }
            }
            (Value::Person(pid), "skill") => {
                if let Some(p) = sim.persons.get_mut(&pid) {
                    let v = apply(op, i64::from(p.skill), value).clamp(0, 1000);
                    p.skill = u16::try_from(v).unwrap_or(0);
                }
            }
            (Value::Rel(a, o), "affinity" | "trust" | "familiarity") => {
                sim.set_rel_field(a, o, b.name, op, value);
            }
            (Value::Household(hh), "budget") => {
                if let Some(h) = sim.eldest_adult(hh)
                    && let Some(p) = sim.persons.get_mut(&h)
                {
                    p.money.0 = apply(op, p.money.0, value / ONE);
                }
            }
            (Value::Place(l), "food") => {
                if let Some(pl) = sim.places.get_mut(usize::from(l.0)) {
                    pl.food = apply(op, pl.food, value / ONE).max(0);
                }
            }
            (Value::Place(l), "prosperity") => {
                if let Some(pl) = sim.places.get_mut(usize::from(l.0)) {
                    let v = apply(op, i64::from(pl.prosperity), value).clamp(100, 3000);
                    pl.prosperity = u16::try_from(v).unwrap_or(1000);
                }
            }
            _ => {}
        }
        let _ = self.place_of(recv);
    }

    fn list(&mut self, l: ListRef) -> Vec<PersonId> {
        let sim = &*self.sim;
        match l.kind {
            0 => sim
                .persons
                .get(&PersonId(l.id))
                .map(|p| {
                    p.children
                        .iter()
                        .copied()
                        .filter(|c| sim.persons.contains_key(c))
                        .collect()
                })
                .unwrap_or_default(),
            1 => sim
                .households
                .get(&ie_types::HouseholdId(u32::try_from(l.id).unwrap_or(0)))
                .map(|h| h.members.iter().copied().collect())
                .unwrap_or_default(),
            2 => sim
                .persons
                .values()
                .filter(|p| u64::from(p.location.0) == l.id)
                .map(|p| p.id)
                .collect(),
            _ => sim.persons.keys().copied().collect(),
        }
    }
}

#[allow(dead_code)]
const _: () = {
    let _ = BUILTINS.len();
    let _ = SimTime::ZERO;
};
