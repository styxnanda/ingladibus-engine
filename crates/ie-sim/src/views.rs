//! Building views from the world (docs/09 §3). Cost is proportional to what is asked for.

use ie_protocol::{
    ActivityView, AncestorNode, ChoicePrompt, MemoryView, PeopleSort, PersonCardView, PersonRow,
    PlaceView, RelView, SummaryView, TreeNode, TreeView, View, ViewRequest,
};
use ie_types::{Permille, PersonId};

use crate::sim::Simulation;

impl Simulation {
    pub(crate) fn row(&self, id: PersonId) -> Option<PersonRow> {
        if let Some(p) = self.persons.get(&id) {
            return Some(PersonRow {
                id,
                given: p.given,
                family: p.family,
                sex: p.sex,
                age_years: u16::try_from(self.age_years_at(p.born, self.now)).unwrap_or(u16::MAX),
                stage: p.stage,
                alive: true,
                partner: p.partner,
                generation: p.generation,
            });
        }
        self.dead.get(&id).map(|h| PersonRow {
            id,
            given: h.given,
            family: h.family,
            sex: h.sex,
            age_years: u16::try_from(self.age_years_at(h.born, h.died)).unwrap_or(u16::MAX),
            stage: h.stage,
            alive: false,
            partner: h.partner,
            generation: h.generation,
        })
    }

    fn children_of(&self, id: PersonId) -> Vec<PersonId> {
        match (self.persons.get(&id), self.dead.get(&id)) {
            (Some(p), _) => p.children.clone(),
            (None, Some(h)) => h.children.clone(),
            (None, None) => Vec::new(),
        }
    }

    fn ancestors(&self, id: PersonId, up: u8) -> Option<AncestorNode> {
        let person = self.row(id)?;
        let (m, f) = self.parents_of(id);
        let sub = |x: Option<PersonId>| {
            if up == 0 {
                None
            } else {
                x.and_then(|x| self.ancestors(x, up - 1)).map(Box::new)
            }
        };
        Some(AncestorNode {
            person,
            mother: sub(m),
            father: sub(f),
        })
    }

    fn descendants(&self, id: PersonId, down: u8) -> Option<TreeNode> {
        let person = self.row(id)?;
        let partner = person.partner.and_then(|q| self.row(q));
        let children = if down == 0 {
            Vec::new()
        } else {
            self.children_of(id)
                .into_iter()
                .filter_map(|c| self.descendants(c, down - 1))
                .collect()
        };
        Some(TreeNode {
            person,
            partner,
            children,
        })
    }

    /// Answer one view request.
    #[must_use]
    pub fn build_view(&mut self, req: &ViewRequest) -> View {
        match req {
            ViewRequest::Summary => {
                let coa = self.content.coming_of_age_age();
                let mut s = SummaryView {
                    population: u32::try_from(self.persons.len()).unwrap_or(u32::MAX),
                    households: u32::try_from(self.households.len()).unwrap_or(u32::MAX),
                    births_this_year: self.stats.births_year,
                    deaths_this_year: self.stats.deaths_year,
                    total_born: self.stats.total_born,
                    total_died: self.stats.total_died,
                    tension: u16::try_from(self.director.tension.clamp(0, 100) * 10).unwrap_or(0),
                    possessed: self.possessed,
                    awaiting_choice: !self.pending.is_empty(),
                    ..SummaryView::default()
                };
                for p in self.persons.values() {
                    if self.now.saturating_since(p.born) < coa {
                        s.children += 1;
                    }
                    if p.partner.is_some() {
                        s.partnered += 1;
                    }
                    if p.pregnant_until.is_some() {
                        s.pregnant += 1;
                    }
                    s.max_generation = s.max_generation.max(p.generation);
                }
                View::Summary(s)
            }
            ViewRequest::People {
                sort,
                include_dead,
                limit,
            } => {
                let mut rows: Vec<PersonRow> =
                    self.persons.keys().filter_map(|id| self.row(*id)).collect();
                match sort {
                    PeopleSort::Id => {}
                    PeopleSort::Age => rows.sort_by_key(|r| (std::cmp::Reverse(r.age_years), r.id)),
                }
                rows.truncate(usize::from(*limit));
                if *include_dead {
                    let room = usize::from(*limit).saturating_sub(rows.len());
                    rows.extend(
                        self.dead
                            .keys()
                            .rev()
                            .take(room)
                            .filter_map(|id| self.row(*id)),
                    );
                }
                View::People(rows)
            }
            ViewRequest::PersonCard(id) => View::PersonCard(self.card(*id).map(Box::new)),
            ViewRequest::Explain(id) => View::Explain(self.explain_now(*id).map(Box::new)),
            ViewRequest::Places => View::Places(self.place_views()),
            ViewRequest::Choices => View::Choices(self.choice_prompts()),
            // The legend is built from the event log, which only the host can read.
            ViewRequest::Legend(_) => View::Legend(Vec::new()),
            ViewRequest::FamilyTree { root, up, down } => {
                let tree = match (self.ancestors(*root, *up), self.descendants(*root, *down)) {
                    (Some(ancestors), Some(descendants)) => Some(Box::new(TreeView {
                        ancestors,
                        descendants,
                    })),
                    _ => None,
                };
                View::FamilyTree(tree)
            }
        }
    }

    fn card(&self, id: PersonId) -> Option<PersonCardView> {
        let row = self.row(id)?;
        let pm = |v: u16| Permille::new(v);
        if let Some(p) = self.persons.get(&id) {
            return Some(PersonCardView {
                row,
                born: p.born,
                died: None,
                mother: p.mother.and_then(|x| self.row(x)),
                father: p.father.and_then(|x| self.row(x)),
                partner: p.partner.and_then(|x| self.row(x)),
                children: p.children.iter().filter_map(|c| self.row(*c)).collect(),
                traits: p.traits.iter().map(|t| pm(*t)).collect(),
                genes: p.genome.clone(),
                health: pm(p.health),
                frailty: pm(p.frailty),
                money: p.money,
                location: p.location,
                household_size: u32::try_from(
                    self.households
                        .get(&p.household)
                        .map_or(0, |h| h.members.len()),
                )
                .unwrap_or(u32::MAX),
                pregnant_until: p.pregnant_until,
                occupation: p.occupation,
                skill: pm(p.skill),
                reputation: p.reputation,
                needs: (0..p.needs.len())
                    .map(|n| (u16::try_from(n).unwrap_or(0), pm(self.need_value(id, n))))
                    .collect(),
                goals: p.goals.clone(),
                activity: p.activity.map(|a| ActivityView {
                    action: a.action,
                    target: a.target.and_then(|t| self.row(t)),
                    ends: a.ends,
                }),
                tags: p
                    .tags
                    .iter()
                    .filter(|(_, e)| *e == 0 || *e > self.now.0)
                    .map(|(s, _)| *s)
                    .collect(),
                memories: p
                    .memories
                    .iter()
                    .rev()
                    .map(|m| MemoryView {
                        kind: m.kind,
                        other: m.other,
                        valence: m.valence,
                        when: m.when,
                    })
                    .collect(),
                relations: {
                    let mut r: Vec<_> = p.rels.iter().collect();
                    r.sort_by_key(|r| {
                        (
                            std::cmp::Reverse(i32::from(r.affinity).abs() + i32::from(r.fam)),
                            r.other,
                        )
                    });
                    r.into_iter()
                        .take(8)
                        .filter_map(|r| {
                            self.row(r.other).map(|other| RelView {
                                other,
                                affinity: r.affinity,
                                trust: r.trust,
                            })
                        })
                        .collect()
                },
                causes: p.causes.clone(),
            });
        }
        let h = self.dead.get(&id)?;
        Some(PersonCardView {
            row,
            born: h.born,
            died: Some((h.died, h.cause)),
            mother: h.mother.and_then(|x| self.row(x)),
            father: h.father.and_then(|x| self.row(x)),
            partner: h.partner.and_then(|x| self.row(x)),
            children: h.children.iter().filter_map(|c| self.row(*c)).collect(),
            traits: h.traits.iter().map(|t| pm(*t)).collect(),
            genes: h.genome.clone(),
            health: pm(h.health),
            frailty: pm(h.frailty),
            money: ie_types::Money::ZERO,
            location: h.location,
            household_size: 0,
            pregnant_until: None,
            occupation: None,
            skill: pm(0),
            reputation: 0,
            needs: Vec::new(),
            goals: Vec::new(),
            activity: None,
            tags: Vec::new(),
            memories: Vec::new(),
            relations: Vec::new(),
            causes: h.causes.clone(),
        })
    }

    fn place_views(&self) -> Vec<PlaceView> {
        self.places
            .iter()
            .enumerate()
            .map(|(i, p)| PlaceView {
                id: ie_types::LocationId(u16::try_from(i).unwrap_or(0)),
                population: self.pop.get(i).copied().unwrap_or(0),
                food: p.food,
                food_price: p.price,
                prosperity: p.prosperity,
                modifiers: p
                    .mods
                    .iter()
                    .filter(|(_, e)| *e > self.now.0)
                    .map(|(s, _)| *s)
                    .collect(),
            })
            .collect()
    }

    fn choice_prompts(&self) -> Vec<ChoicePrompt> {
        self.pending
            .iter()
            .filter_map(|p| {
                let def = self.content.storylets.get(usize::from(p.def))?;
                Some(ChoicePrompt {
                    instance: p.instance,
                    storylet: p.def,
                    who: p.a,
                    other: p.b,
                    options: def.choices.iter().map(|c| c.label.clone()).collect(),
                })
            })
            .collect()
    }
}
