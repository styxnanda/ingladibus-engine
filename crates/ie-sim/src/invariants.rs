//! Invariant checker (docs/12 §2). Returns violations; never panics.

use ie_types::PersonId;

use crate::model::SimEvent;
use crate::sim::Simulation;

impl Simulation {
    pub(crate) fn parents_of(&self, id: PersonId) -> (Option<PersonId>, Option<PersonId>) {
        match (self.persons.get(&id), self.dead.get(&id)) {
            (Some(p), _) => (p.mother, p.father),
            (None, Some(h)) => (h.mother, h.father),
            (None, None) => (None, None),
        }
    }

    /// Check cross-references. An empty result means the world is consistent.
    #[must_use]
    pub fn check_invariants(&self) -> Vec<String> {
        let mut v = Vec::new();
        for (id, p) in &self.persons {
            if self.dead.contains_key(id) {
                v.push(format!("{id:?} is both alive and dead"));
            }
            if p.id != *id {
                v.push(format!("{id:?} stored under the wrong key"));
            }
            if let Some(q) = p.partner {
                match self.persons.get(&q) {
                    Some(o) if o.partner == Some(*id) => {}
                    _ => v.push(format!("{id:?} partner {q:?} is not reciprocal")),
                }
            }
            match self.households.get(&p.household) {
                Some(h) if h.members.contains(id) => {}
                _ => v.push(format!("{id:?} missing from household {:?}", p.household)),
            }
            for parent in [p.mother, p.father].into_iter().flatten() {
                let born = self
                    .persons
                    .get(&parent)
                    .map(|x| x.born)
                    .or_else(|| self.dead.get(&parent).map(|x| x.born));
                match born {
                    Some(b) if b <= p.born => {}
                    _ => v.push(format!("{id:?} parent {parent:?} missing or younger")),
                }
            }
            if p.death_at < self.now {
                v.push(format!("{id:?} should already be dead"));
            }
            if p.health > 1000 || p.frailty > 1000 || p.traits.iter().any(|t| *t > 1000) {
                v.push(format!("{id:?} has out-of-range permille values"));
            }
            if p.pregnant_until.is_some() && p.pregnancy_father.is_none() && p.partner.is_none() {
                v.push(format!("{id:?} pregnant without any father"));
            }
        }
        for (hid, h) in &self.households {
            if h.members.is_empty() {
                v.push(format!("household {hid:?} is empty"));
            }
            for m in &h.members {
                match self.persons.get(m) {
                    Some(p) if p.household == *hid => {}
                    _ => v.push(format!(
                        "household {hid:?} lists {m:?} who is elsewhere or dead"
                    )),
                }
            }
        }
        for (id, h) in &self.dead {
            if h.id != *id || h.died < h.born {
                v.push(format!("{id:?} has an inconsistent historical record"));
            }
        }
        for item in self.queue.state().events {
            if item.time < self.now {
                v.push(format!(
                    "scheduled event in the past: {:?} at {:?}",
                    item.event, item.time
                ));
            }
            if let SimEvent::Birthday(id) | SimEvent::HealthCheck(id) = item.event {
                let _ = id;
            }
        }
        if self.next_person
            <= self
                .persons
                .keys()
                .chain(self.dead.keys())
                .map(|p| p.0)
                .max()
                .unwrap_or(0)
        {
            v.push("next person id is not fresh".to_string());
        }
        v
    }
}
