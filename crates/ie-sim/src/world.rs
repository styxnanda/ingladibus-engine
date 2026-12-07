//! Settlements, food, careers and migration (docs/07). One pass per month keeps the cost
//! proportional to the population, never to the number of days.

use ie_protocol::{CauseRef, EventKind, ParticipantRole, Sex};
use ie_types::rng::{Purpose, stream};
use ie_types::{DAY, HouseholdId, LocationId, PersonId};

use crate::dist::below;
use crate::model::{Household, SimEvent};
use crate::sim::{Simulation, salt};

/// Share of a household's food bill that neighbours and charity cover when it cannot pay.
const CHARITY: f64 = 0.45;
const TAG_IMMIGRANT: u64 = 0xA1;
const TAG_TRAVEL: u64 = 0xA2;

impl Simulation {
    // ---- modifiers -------------------------------------------------------------------

    pub(crate) fn place_has(&self, l: LocationId, sym: u32) -> bool {
        self.places
            .get(usize::from(l.0))
            .is_some_and(|p| p.mods.iter().any(|(s, e)| *s == sym && *e > self.now.0))
    }

    pub(crate) fn place_add_modifier(&mut self, l: LocationId, sym: u32, days: i64) {
        let expiry = self
            .now
            .0
            .saturating_add(u64::try_from(days.max(1)).unwrap_or(1).saturating_mul(DAY));
        if let Some(p) = self.places.get_mut(usize::from(l.0)) {
            p.mods.retain(|(s, _)| *s != sym);
            p.mods.push((sym, expiry));
            p.mods.sort_unstable();
        }
    }

    // ---- careers ---------------------------------------------------------------------

    pub(crate) fn set_role(&mut self, id: PersonId, role: Option<u16>, announce: bool) {
        let Some(p) = self.persons.get_mut(&id) else {
            return;
        };
        let (old, loc) = (p.occupation, p.location);
        if old == role {
            return;
        }
        p.occupation = role;
        if role.is_some() {
            p.skill = p.skill.min(300);
        }
        if let Some(r) = old
            && let Some(c) = self
                .role_count
                .get_mut(usize::from(loc.0))
                .and_then(|v| v.get_mut(usize::from(r)))
        {
            *c = c.saturating_sub(1);
        }
        if let Some(r) = role
            && let Some(c) = self
                .role_count
                .get_mut(usize::from(loc.0))
                .and_then(|v| v.get_mut(usize::from(r)))
        {
            *c += 1;
        }
        if announce {
            self.emit(
                15,
                EventKind::RoleChanged { person: id, role },
                &[(id, ParticipantRole::Actor)],
            );
        }
    }

    /// Choose the best-fitting open role for someone old enough.
    pub(crate) fn assign_role(&mut self, id: PersonId, announce: bool) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        let (age, loc, mother, father) = (
            self.now.saturating_since(p.born),
            p.location,
            p.mother,
            p.father,
        );
        let parent_roles: Vec<u16> = [mother, father]
            .into_iter()
            .flatten()
            .filter_map(|q| self.persons.get(&q).and_then(|x| x.occupation))
            .collect();
        let content = self.content.clone();
        let mut best: Option<(i64, u16)> = None;
        for (i, r) in content.roles.iter().enumerate() {
            let Ok(ri) = u16::try_from(i) else { break };
            if age < r.min_age {
                continue;
            }
            let held = self
                .role_count
                .get(usize::from(loc.0))
                .and_then(|v| v.get(i))
                .copied()
                .unwrap_or(0);
            if r.slots > 0 && held >= r.slots {
                continue;
            }
            let mut score = self.run_num(&r.fit, id, None);
            if r.hereditary && parent_roles.contains(&ri) {
                score += 300;
            }
            if best.is_none_or(|(s, _)| score > s) {
                best = Some((score, ri));
            }
        }
        if let Some((_, r)) = best {
            self.set_role(id, Some(r), announce);
        }
    }

    // ---- movement --------------------------------------------------------------------

    /// Move a person (with partner and young children from the same household) to a new
    /// household in another settlement.
    pub(crate) fn relocate(&mut self, id: PersonId, dest: LocationId) {
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        if p.location == dest || usize::from(dest.0) >= self.places.len() {
            return;
        }
        let from = p.location;
        let hh = p.household;
        let coa = self.content.coming_of_age_age();
        let mut group = vec![id];
        if let Some(q) = p
            .partner
            .and_then(|q| self.persons.get(&q))
            .filter(|q| q.household == hh)
        {
            group.push(q.id);
        }
        for c in &p.children {
            if let Some(ch) = self.persons.get(c)
                && ch.household == hh
                && self.now.saturating_since(ch.born) < coa
            {
                group.push(*c);
            }
        }
        let new_hh = HouseholdId(self.next_household);
        self.next_household += 1;
        self.households.insert(
            new_hh,
            Household {
                members: std::collections::BTreeSet::new(),
                home: dest,
            },
        );
        for m in group {
            self.move_to_household(m, new_hh);
        }
        self.emit(
            20,
            EventKind::Moved {
                person: id,
                from,
                to: dest,
            },
            &[(id, ParticipantRole::Actor)],
        );
    }

    /// Newcomers settle in `place`.
    pub(crate) fn immigrate(&mut self, place: LocationId, n: u32) {
        for i in 0..n {
            let mut rng = stream(
                self.seed,
                Purpose::WorldGen,
                self.next_person,
                salt(self.now, TAG_IMMIGRANT),
            );
            let sex = if i % 2 == 0 { Sex::Female } else { Sex::Male };
            let tpy = self.tpy();
            let age = 18 * tpy + below(&mut rng, 17 * tpy);
            let hh = HouseholdId(self.next_household);
            self.next_household += 1;
            self.households.insert(
                hh,
                Household {
                    members: std::collections::BTreeSet::new(),
                    home: place,
                },
            );
            let id = self.create_adult(sex, age, hh, place, TAG_IMMIGRANT);
            self.emit(
                20,
                EventKind::Moved {
                    person: id,
                    from: LocationId(u16::MAX),
                    to: place,
                },
                &[(id, ParticipantRole::Actor)],
            );
        }
    }

    /// Pick a place other than `from`, at random.
    pub(crate) fn random_other_place(&self, id: PersonId, from: LocationId) -> Option<LocationId> {
        let n = self.places.len();
        if n < 2 {
            return None;
        }
        let mut rng = self.person_stream(id, Purpose::Decision, TAG_TRAVEL);
        let k = usize::try_from(below(&mut rng, (n - 1) as u64)).unwrap_or(0);
        let k = if k >= usize::from(from.0) { k + 1 } else { k };
        u16::try_from(k).ok().map(LocationId)
    }

    // ---- the month -------------------------------------------------------------------

    pub(crate) fn on_monthly(&mut self) {
        let tpy = self.tpy();
        let next = self.now.saturating_add(tpy / 12);
        self.queue.schedule(next, SimEvent::Monthly);
        let date = self.content.calendar.date(self.now);
        let months = u64::try_from(self.content.calendar.month_lengths().len())
            .unwrap_or(12)
            .max(1);
        let content = self.content.clone();
        let eco = &content.economy;
        let curve_len = eco.harvest_curve.len() as u64;
        let m = u64::from(date.month.saturating_sub(1));
        let curve_ix =
            usize::try_from((m * curve_len / months).min(curve_len.saturating_sub(1))).unwrap_or(0);
        // The curve is per month of the year; with a finer or coarser curve each slot is
        // scaled so a full year still adds up to one harvest.
        let share = eco.harvest_curve.get(curve_ix).copied().unwrap_or(0.0)
            * (curve_len as f64 / months as f64);

        // Settlements: harvest, eating, prices, prosperity.
        let mut supply = vec![1.0f64; self.places.len()];
        for i in 0..self.places.len() {
            let n = i64::from(self.pop.get(i).copied().unwrap_or(0));
            let now = self.now.0;
            let place = &mut self.places[i];
            place.mods.retain(|(_, e)| *e > now);
            let mut harvest_mult = 1.0;
            let mut drift = 0i32;
            for (sym, _) in &place.mods {
                if let Some(md) = eco.modifiers.iter().find(|x| x.sym == *sym) {
                    harvest_mult *= md.harvest;
                    drift += md.prosperity;
                }
            }
            let harvest = (eco.harvest_per_capita as f64
                * n as f64
                * (f64::from(place.prosperity) / 1000.0)
                * share
                * harvest_mult)
                .round() as i64;
            let demand = n * eco.ration;
            let cap = (n.max(10) * eco.ration * eco.stock_cap_months).max(1);
            place.food = (place.food + harvest).min(cap);
            let eaten = place.food.min(demand);
            place.food -= eaten;
            supply[i] = if demand == 0 {
                1.0
            } else {
                eaten as f64 / demand as f64
            };
            let cover = if demand == 0 {
                f64::from(u32::try_from(eco.stock_cap_months).unwrap_or(8))
            } else {
                place.food as f64 / demand as f64
            };
            place.price = ((eco.base_price as f64 * (1.0 + eco.price_k * (3.0 - cover))).round()
                as i64)
                .clamp(eco.price_min, eco.price_max);
            let mut p = i32::from(place.prosperity);
            p += drift + (1000 - p) / 24;
            if supply[i] < 0.85 {
                p -= ((1.0 - supply[i]) * 40.0) as i32;
            }
            place.prosperity = u16::try_from(p.clamp(300, 2000)).unwrap_or(1000);
        }

        // Households eat; the bill is paid from members' money, richest first.
        let hh_ids: Vec<HouseholdId> = self.households.keys().copied().collect();
        let hunger = self.lookup.need_hunger;
        for hid in hh_ids {
            let Some(h) = self.households.get(&hid) else {
                continue;
            };
            let place = usize::from(h.home.0);
            let members: Vec<PersonId> = h.members.iter().copied().collect();
            let price = self.places.get(place).map_or(1, |p| p.price);
            let cost = price * eco.ration * i64::try_from(members.len()).unwrap_or(0);
            let mut left = cost;
            if cost > 0 {
                let mut order: Vec<(i64, PersonId)> = members
                    .iter()
                    .filter_map(|q| self.persons.get(q).map(|p| (p.money.0, p.id)))
                    .collect();
                order.sort_by_key(|(money, id)| (std::cmp::Reverse(*money), *id));
                for (money, q) in order {
                    if left == 0 {
                        break;
                    }
                    let pay = money.max(0).min(left);
                    if pay > 0
                        && let Some(p) = self.persons.get_mut(&q)
                    {
                        p.money.0 -= pay;
                        left -= pay;
                    }
                }
            }
            let afford = if cost == 0 {
                1.0
            } else {
                (1.0 - left as f64 / cost as f64).max(CHARITY)
            };
            let fed = (supply.get(place).copied().unwrap_or(1.0) * afford).clamp(0.0, 1.0);
            if let Some(n) = hunger {
                let v = ((1.0 - fed) * 1000.0).round() as i64;
                for q in members {
                    self.set_need(q, usize::from(n), v);
                }
            }
        }

        // People: need damage, recovery, tags, fading relationships, careers.
        let ids: Vec<PersonId> = self.persons.keys().copied().collect();
        for id in ids {
            self.monthly_person(id);
        }
    }

    fn monthly_person(&mut self, id: PersonId) {
        let content = self.content.clone();
        let now = self.now;
        let Some(p) = self.persons.get_mut(&id) else {
            return;
        };
        p.tags.retain(|(_, e)| *e == 0 || *e > now.0);
        let horizon = now
            .0
            .saturating_sub(11 * self.content.calendar.ticks_per_year());
        p.fired.retain(|(_, t)| t.0 >= horizon);
        p.reputation -= p.reputation / 120;
        // Needs that hurt when they pile up.
        let mut damage = 0i64;
        let mut worst: Option<u16> = None;
        // Drifting needs only matter to people who run their own days; hunger hits everyone.
        let acts = self.persons.get(&id).is_some_and(|p| {
            content
                .stage(p.stage)
                .is_some_and(|s| s.can_work || s.can_court)
        });
        for (i, def) in content.needs.iter().enumerate() {
            if def.damage <= 0 || (def.rate != 0 && !acts) {
                continue;
            }
            let v = i64::from(self.need_value(id, i));
            let urgent = i64::from(def.urgent);
            if v >= i64::from(def.critical) {
                let d = i64::from(def.damage) * 30 * (v - urgent) / (1000 - urgent).max(1);
                if d > 0 {
                    worst = worst.or(u16::try_from(i).ok());
                }
                damage += d;
            }
        }
        let Some(p) = self.persons.get(&id) else {
            return;
        };
        let health = i64::from(p.health);
        let sick = p
            .tags
            .iter()
            .any(|(s, _)| self.content.symbols.name(*s) == "sick");
        let cap = i64::from(p.max_health);
        if damage > 0 {
            if let Some(n) = worst {
                self.note_cause(id, CauseRef::Need(n));
            }
            let h = u16::try_from((health - damage).clamp(0, 1000)).unwrap_or(0);
            self.set_health(id, h);
        } else if !sick && health < cap {
            let h = u16::try_from((health + 45).min(cap)).unwrap_or(0);
            self.set_health(id, h);
        }
        if !self.persons.contains_key(&id) {
            return;
        }
        self.fade_relations(id);
        let (works, unemployed) = self.persons.get(&id).map_or((false, false), |p| {
            (
                content.stage(p.stage).is_some_and(|s| s.can_work),
                p.occupation.is_none(),
            )
        });
        if works && unemployed {
            self.assign_role(id, true);
        }
    }
}
