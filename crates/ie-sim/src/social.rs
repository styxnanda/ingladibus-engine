//! Person-level state helpers: needs, tags, memories, relationships, health (docs/04, docs/06).

use ie_protocol::{DeathCause, EventKind, ParticipantRole};
use ie_types::rng::{Purpose, stream};
use ie_types::{DAY, PersonId};

use crate::model::{MEMORY_CAP, Memory, REL_CAP, Rel, SimEvent};
use crate::sim::{Simulation, salt};

/// Affinity beyond which a feeling becomes an event (permille).
const FEELING: i32 = 700;

impl Simulation {
    /// Pressure of a need right now (0..=1000), computed lazily from its last set value.
    #[must_use]
    pub(crate) fn need_value(&self, id: PersonId, need: usize) -> u16 {
        let (Some(p), Some(def)) = (self.persons.get(&id), self.content.needs.get(need)) else {
            return 0;
        };
        let Some(slot) = p.needs.get(need) else {
            return 0;
        };
        let ticks = i64::try_from(self.now.saturating_since(slot.at)).unwrap_or(i64::MAX);
        let delta = i64::from(def.rate).saturating_mul(ticks) / i64::try_from(DAY).unwrap_or(1);
        u16::try_from((i64::from(slot.base) + delta).clamp(0, 1000)).unwrap_or(0)
    }

    pub(crate) fn set_need(&mut self, id: PersonId, need: usize, value: i64) {
        let now = self.now;
        if let Some(slot) = self
            .persons
            .get_mut(&id)
            .and_then(|p| p.needs.get_mut(need))
        {
            slot.base = u16::try_from(value.clamp(0, 1000)).unwrap_or(0);
            slot.at = now;
        }
    }

    pub(crate) fn has_tag(&self, id: PersonId, sym: u32) -> bool {
        self.persons.get(&id).is_some_and(|p| {
            p.tags
                .iter()
                .any(|(s, e)| *s == sym && (*e == 0 || *e > self.now.0))
        })
    }

    pub(crate) fn add_tag(&mut self, id: PersonId, sym: u32, days: i64) {
        let expiry = if days <= 0 {
            0
        } else {
            self.now
                .0
                .saturating_add(u64::try_from(days).unwrap_or(0).saturating_mul(DAY))
        };
        if let Some(p) = self.persons.get_mut(&id) {
            p.tags.retain(|(s, _)| *s != sym);
            if p.tags.len() < 16 {
                p.tags.push((sym, expiry));
            }
        }
        self.note_cause(id, ie_protocol::CauseRef::Tag(sym));
    }

    pub(crate) fn remove_tag(&mut self, id: PersonId, sym: u32) {
        if let Some(p) = self.persons.get_mut(&id) {
            p.tags.retain(|(s, _)| *s != sym);
        }
    }

    /// Record an episode. When the ring is full the least vivid, oldest one is forgotten.
    pub(crate) fn add_memory(
        &mut self,
        id: PersonId,
        kind: u32,
        other: Option<PersonId>,
        valence: i64,
        salience: i64,
    ) {
        let now = self.now;
        let Some(p) = self.persons.get_mut(&id) else {
            return;
        };
        p.memories.retain(|m| !(m.kind == kind && m.other == other));
        p.memories.push(Memory {
            kind,
            other,
            valence: i16::try_from(valence.clamp(-1000, 1000)).unwrap_or(0),
            salience: u16::try_from(salience.clamp(0, 1000)).unwrap_or(0),
            when: now,
        });
        if p.memories.len() > MEMORY_CAP
            && let Some(i) = p
                .memories
                .iter()
                .enumerate()
                .min_by_key(|(i, m)| (m.salience, m.when, *i))
                .map(|(i, _)| i)
        {
            p.memories.remove(i);
        }
    }

    /// Change health; crossing the frailty line re-samples the natural death time.
    pub(crate) fn set_health(&mut self, id: PersonId, health: u16) {
        let Some(p) = self.persons.get_mut(&id) else {
            return;
        };
        let was_low = p.health < 300;
        p.health = health.min(1000);
        let (born, frailty, now_low) = (p.born, p.frailty, p.health < 300);
        if health == 0 {
            let hungry = self.lookup.need_hunger.is_some_and(|n| {
                let urgent = self
                    .content
                    .needs
                    .get(usize::from(n))
                    .map_or(1000, |d| d.urgent);
                self.need_value(id, usize::from(n)) >= urgent
            });
            self.kill(
                id,
                if hungry {
                    DeathCause::Starvation
                } else {
                    DeathCause::Background
                },
            );
            return;
        }
        if was_low != now_low {
            let at = self.sample_death(id, born, health, frailty);
            if let Some(p) = self.persons.get_mut(&id) {
                p.death_at = at;
            }
            self.schedule(at, SimEvent::HealthCheck(id));
        }
    }

    // ---- relationships ---------------------------------------------------------------

    /// How `a` sees `o`, if they know them.
    pub(crate) fn rel_of(&self, a: PersonId, o: PersonId) -> Option<&Rel> {
        let p = self.persons.get(&a)?;
        p.rels
            .binary_search_by_key(&o, |r| r.other)
            .ok()
            .and_then(|i| p.rels.get(i))
    }

    fn rel_mut(&mut self, a: PersonId, o: PersonId) -> Option<&mut Rel> {
        let p = self.persons.get_mut(&a)?;
        match p.rels.binary_search_by_key(&o, |r| r.other) {
            Ok(i) => p.rels.get_mut(i),
            Err(mut i) => {
                if p.rels.len() >= REL_CAP {
                    // Forget the least significant acquaintance.
                    let drop = p
                        .rels
                        .iter()
                        .enumerate()
                        .min_by_key(|(i, r)| (i32::from(r.affinity).abs() + i32::from(r.fam), *i))
                        .map(|(i, _)| i)?;
                    p.rels.remove(drop);
                    if drop < i {
                        i -= 1; // keep the list sorted: the slot moved down
                    }
                }
                let at = i.min(p.rels.len());
                p.rels.insert(
                    at,
                    Rel {
                        other: o,
                        affinity: 0,
                        trust: 100,
                        fam: 0,
                    },
                );
                p.rels.get_mut(at)
            }
        }
    }

    /// Adjust how `a` sees `o`. Crossing a strong feeling is an event.
    pub(crate) fn bump_rel(
        &mut self,
        a: PersonId,
        o: PersonId,
        d_aff: i32,
        d_fam: i32,
        d_trust: i32,
    ) {
        if a == o || !self.persons.contains_key(&o) {
            return;
        }
        let Some(r) = self.rel_mut(a, o) else {
            return;
        };
        let before = i32::from(r.affinity);
        let after = (before + d_aff).clamp(-1000, 1000);
        r.affinity = i16::try_from(after).unwrap_or(0);
        r.fam = u16::try_from((i32::from(r.fam) + d_fam).clamp(0, 1000)).unwrap_or(0);
        r.trust = u16::try_from((i32::from(r.trust) + d_trust).clamp(0, 1000)).unwrap_or(0);
        let crossed = (before.abs() < FEELING && after.abs() >= FEELING)
            || (before > -FEELING && after <= -FEELING)
            || (before < FEELING && after >= FEELING);
        if crossed {
            self.emit(
                25,
                EventKind::RelationshipChanged {
                    a,
                    b: o,
                    affinity: i16::try_from(after).unwrap_or(0),
                },
                &[(a, ParticipantRole::Actor), (o, ParticipantRole::Target)],
            );
            self.fire_on_event(ie_content::EventTrigger::RelationshipChanged, a, Some(o));
        }
    }

    /// Assignment from an expression (`a.rel(b).affinity -= 0.8`).
    pub(crate) fn set_rel_field(
        &mut self,
        a: PersonId,
        o: PersonId,
        field: &str,
        op: ie_expr::AssignOp,
        value: i64,
    ) {
        let Some(cur) = self.rel_of(a, o).copied().or(Some(Rel {
            other: o,
            affinity: 0,
            trust: 100,
            fam: 0,
        })) else {
            return;
        };
        let old = match field {
            "affinity" => i64::from(cur.affinity),
            "trust" => i64::from(cur.trust),
            _ => i64::from(cur.fam),
        };
        let new = match op {
            ie_expr::AssignOp::Set => value,
            ie_expr::AssignOp::Add => old + value,
            ie_expr::AssignOp::Sub => old - value,
        };
        let delta = i32::try_from((new - old).clamp(-2000, 2000)).unwrap_or(0);
        match field {
            "affinity" => self.bump_rel(a, o, delta, 0, 0),
            "trust" => self.bump_rel(a, o, 0, 0, delta),
            _ => self.bump_rel(a, o, 0, delta, 0),
        }
    }

    /// Draw a deterministic stream for a person's decision-like choices.
    pub(crate) fn person_stream(
        &self,
        id: PersonId,
        purpose: Purpose,
        tag: u64,
    ) -> ie_types::rng::ChaCha8Rng {
        stream(self.seed, purpose, id.0, salt(self.now, tag))
    }

    /// Month-end upkeep of one person's relationships: feelings fade, the dead are forgotten.
    pub(crate) fn fade_relations(&mut self, id: PersonId) {
        let Some(mut rels) = self
            .persons
            .get_mut(&id)
            .map(|p| std::mem::take(&mut p.rels))
        else {
            return;
        };
        rels.retain_mut(|r| {
            r.fam = r.fam - r.fam / 24;
            r.affinity -= r.affinity / 60;
            let alive = self.persons.contains_key(&r.other);
            alive || r.affinity.abs() > 300
        });
        if let Some(p) = self.persons.get_mut(&id) {
            p.rels = rels;
        }
    }
}
