//! Tales v0: a Markdown world report built only from recorded events (docs/15).
//!
//! The report is a pure function of the save database and the text tables: no clock, no
//! randomness, no floating point. Every prose line ends with an invisible comment
//! `<!-- ev:1,2 -->` naming the events it was written from, so nothing in it is invented.

use std::collections::BTreeMap;
use std::path::Path;

use ie_protocol::{DeathCause, DomainEvent, EventKind, TextBundle};
use ie_types::{DAY, PersonId};
use rusqlite::{Connection, OpenFlags};

/// Why a report could not be made.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum TalesError {
    /// The database could not be opened or read.
    Db(String),
}

impl std::fmt::Display for TalesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TalesError::Db(e) => write!(f, "cannot read the world database: {e}"),
        }
    }
}

impl std::error::Error for TalesError {}

impl From<rusqlite::Error> for TalesError {
    fn from(e: rusqlite::Error) -> Self {
        TalesError::Db(e.to_string())
    }
}

/// Report settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalesOptions {
    /// Years per era.
    pub era_years: u32,
    /// Arcs shown per era.
    pub arcs_per_era: usize,
    /// Notable single events shown per era.
    pub notable_per_era: usize,
    /// Events at or above this importance count as notable.
    pub notable_importance: u8,
}

impl Default for TalesOptions {
    fn default() -> Self {
        TalesOptions {
            era_years: 50,
            arcs_per_era: 6,
            notable_per_era: 5,
            notable_importance: 40,
        }
    }
}

/// The kinds of arc the detectors find.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Debug)]
pub enum ArcKind {
    /// A partnership ended by a death.
    RomanceAndLoss,
    /// Two people turned against each other.
    Feud,
    /// A legacy passed down at least two steps.
    Dynasty,
    /// Someone left home and later returned.
    ExileAndReturn,
    /// A sharp event hit a settlement.
    Disaster,
    /// A person climbed through several posts.
    Career,
}

impl ArcKind {
    fn key(self) -> &'static str {
        match self {
            ArcKind::RomanceAndLoss => "text.tales.arc.romance",
            ArcKind::Feud => "text.tales.arc.feud",
            ArcKind::Dynasty => "text.tales.arc.dynasty",
            ArcKind::ExileAndReturn => "text.tales.arc.exile",
            ArcKind::Disaster => "text.tales.arc.disaster",
            ArcKind::Career => "text.tales.arc.career",
        }
    }
}

/// A pattern over events.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Arc {
    /// What kind.
    pub kind: ArcKind,
    /// Indexes into the event list, in time order.
    pub events: Vec<usize>,
    /// Significance: importance x reach, plus a persistence term.
    pub significance: u64,
    /// Year it began.
    pub from: u64,
    /// Year it ended.
    pub to: u64,
}

fn load(path: &Path) -> Result<Vec<DomainEvent>, TalesError> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut st = conn.prepare("SELECT data FROM events ORDER BY id")?;
    let rows = st.query_map([], |r| r.get::<_, Vec<u8>>(0))?;
    let mut out = Vec::new();
    for row in rows {
        let bytes = row?;
        if let Ok(e) = postcard::from_bytes::<DomainEvent>(&bytes) {
            out.push(e);
        }
    }
    Ok(out)
}

/// Detect arcs in a time-ordered event list. `tpy` is ticks per year.
#[must_use]
pub fn detect_arcs(events: &[DomainEvent], tpy: u64) -> Vec<Arc> {
    let year = |i: usize| events.get(i).map_or(0, |e| e.time.0 / tpy.max(1) + 1);
    let mut arcs: Vec<Arc> = Vec::new();
    let mut push = |kind: ArcKind, mut idx: Vec<usize>| {
        idx.sort_unstable();
        idx.dedup();
        if idx.len() < 2 && kind != ArcKind::Disaster {
            return;
        }
        let Some((&first, &last)) = idx.first().zip(idx.last()) else {
            return;
        };
        let mut people: Vec<PersonId> = Vec::new();
        let mut weight = 0u64;
        for &i in &idx {
            if let Some(e) = events.get(i) {
                weight += u64::from(e.importance).max(1);
                people.extend(e.participants.iter().map(|p| p.person));
            }
        }
        people.sort_unstable();
        people.dedup();
        let (from, to) = (year(first), year(last));
        arcs.push(Arc {
            kind,
            events: idx,
            significance: weight * (1 + people.len() as u64) + 10 * (to - from),
            from,
            to,
        });
    };

    let mut by_person: BTreeMap<PersonId, Vec<usize>> = BTreeMap::new();
    let mut died: BTreeMap<PersonId, usize> = BTreeMap::new();
    let mut feuds: BTreeMap<(PersonId, PersonId), Vec<usize>> = BTreeMap::new();
    let mut pair_events: BTreeMap<(PersonId, PersonId), Vec<usize>> = BTreeMap::new();
    for (i, e) in events.iter().enumerate() {
        for p in &e.participants {
            by_person.entry(p.person).or_default().push(i);
        }
        if let EventKind::Died { person, .. } = &e.kind {
            died.entry(*person).or_insert(i);
        }
        let pair = match e.participants.as_slice() {
            [a, b, ..] if a.person != b.person => {
                Some((a.person.min(b.person), a.person.max(b.person)))
            }
            _ => None,
        };
        match (&e.kind, pair) {
            (EventKind::RelationshipChanged { affinity, .. }, Some(k)) if *affinity < 0 => {
                feuds.entry(k).or_default().push(i);
            }
            (EventKind::Storylet { .. }, Some(k)) => pair_events.entry(k).or_default().push(i),
            _ => {}
        }
    }
    // Romance and loss.
    for (i, e) in events.iter().enumerate() {
        if let EventKind::Partnered { a, b } = &e.kind {
            let end = [a, b]
                .iter()
                .filter_map(|p| died.get(p).copied().map(|d| (d, **p)))
                .filter(|(d, _)| *d > i)
                .min();
            if let Some((d, _)) = end {
                push(ArcKind::RomanceAndLoss, vec![i, d]);
            }
        }
    }
    // Feuds: negative turns, plus any storylet that involved both.
    for (k, mut v) in feuds {
        let first = v.first().copied().unwrap_or(0);
        if let Some(extra) = pair_events.get(&k) {
            v.extend(extra.iter().copied().filter(|i| *i >= first));
        }
        v.sort_unstable();
        v.dedup();
        // Keep the opening and the end of a long quarrel.
        if v.len() > 8 {
            let tail = v.split_off(v.len() - 4);
            v.truncate(4);
            v.extend(tail);
        }
        push(ArcKind::Feud, v);
    }
    // Dynasty: an inheritance that was itself passed on.
    let inherits: Vec<(usize, PersonId, PersonId)> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.kind {
            EventKind::Inherited { from, to, .. } => Some((i, *from, *to)),
            _ => None,
        })
        .collect();
    for (i, _, heir) in &inherits {
        for (j, from, _) in &inherits {
            if from == heir && j > i {
                push(ArcKind::Dynasty, vec![*i, *j]);
            }
        }
    }
    // Exile and return, and careers.
    for list in by_person.values() {
        let moves: Vec<(usize, ie_types::LocationId, ie_types::LocationId)> = list
            .iter()
            .filter_map(|&i| match events.get(i).map(|e| &e.kind) {
                Some(EventKind::Moved { from, to, .. }) => Some((i, *from, *to)),
                _ => None,
            })
            .collect();
        if let Some((first, home, _)) = moves.first().copied()
            && let Some((back, _, _)) = moves
                .iter()
                .skip(1)
                .find(|(i, _, to)| *to == home && year(*i) >= year(first) + 2)
        {
            push(ArcKind::ExileAndReturn, vec![first, *back]);
        }
        let roles: Vec<usize> = list
            .iter()
            .copied()
            .filter(|&i| {
                matches!(
                    events.get(i).map(|e| &e.kind),
                    Some(EventKind::RoleChanged { role: Some(_), .. })
                )
            })
            .collect();
        if roles.len() >= 2 {
            push(ArcKind::Career, roles);
        }
    }
    // Disasters: storylets that hit a whole settlement.
    for (i, e) in events.iter().enumerate() {
        if matches!(e.kind, EventKind::Storylet { .. })
            && e.participants.is_empty()
            && e.importance >= 60
        {
            push(ArcKind::Disaster, vec![i]);
        }
    }
    arcs.sort_by(|a, b| {
        b.significance
            .cmp(&a.significance)
            .then(a.events.cmp(&b.events))
            .then(a.kind.cmp(&b.kind))
    });
    arcs
}

struct Writer<'a> {
    t: &'a TextBundle,
    events: &'a [DomainEvent],
    tpy: u64,
    out: String,
}

impl Writer<'_> {
    fn year(&self, e: &DomainEvent) -> u64 {
        e.time.0 / self.tpy.max(1) + 1
    }

    fn place(&self, id: ie_types::LocationId) -> &str {
        self.t
            .locations
            .get(usize::from(id.0))
            .map_or("?", String::as_str)
    }

    fn who(&self, e: &DomainEvent, id: PersonId) -> String {
        e.participants.iter().find(|p| p.person == id).map_or_else(
            || format!("#{}", id.0),
            |p| format!("{} {}", self.t.name(p.given), self.t.name(p.family)),
        )
    }

    /// Choose a template variant by event id: `key`, or `key.0`, `key.1`... when present.
    fn template(&self, key: &str, id: u64) -> String {
        let mut n = 0u64;
        while self.t.text.contains_key(&format!("{key}.{n}")) {
            n += 1;
        }
        if n == 0 {
            self.t.text(key).to_string()
        } else {
            self.t.text(&format!("{key}.{}", id % n)).to_string()
        }
    }

    fn fill(&self, key: &str, e: &DomainEvent, vars: &[(&str, String)]) -> String {
        let mut s = self.template(key, e.id.0);
        for (k, v) in vars {
            s = s.replace(&format!("{{{k}}}"), v);
        }
        s
    }

    /// One sentence for one event, from that event alone.
    fn sentence(&self, e: &DomainEvent) -> String {
        match &e.kind {
            EventKind::Born { child, at, .. } => self.fill(
                "text.tales.born",
                e,
                &[
                    ("a", self.who(e, *child)),
                    ("place", self.place(*at).into()),
                ],
            ),
            EventKind::Died {
                person,
                cause,
                age_years,
            } => {
                let cause_text = match cause {
                    DeathCause::Custom(i) => self
                        .t
                        .causes
                        .get(usize::from(*i))
                        .cloned()
                        .unwrap_or_else(|| "?".into()),
                    DeathCause::Aging => self.t.text("text.cause.aging").into(),
                    DeathCause::Background => self.t.text("text.cause.background").into(),
                    DeathCause::Infancy => self.t.text("text.cause.infancy").into(),
                    DeathCause::Childbirth => self.t.text("text.cause.childbirth").into(),
                    DeathCause::Starvation => self.t.text("text.cause.starvation").into(),
                };
                self.fill(
                    "text.tales.died",
                    e,
                    &[
                        ("a", self.who(e, *person)),
                        ("age", age_years.to_string()),
                        ("cause", cause_text),
                    ],
                )
            }
            EventKind::ComingOfAge { person } => {
                self.fill("text.tales.came_of_age", e, &[("a", self.who(e, *person))])
            }
            EventKind::Partnered { a, b } => self.fill(
                "text.tales.partnered",
                e,
                &[("a", self.who(e, *a)), ("b", self.who(e, *b))],
            ),
            EventKind::Inherited { from, to, .. } => self.fill(
                "text.tales.inherited",
                e,
                &[("a", self.who(e, *to)), ("b", self.who(e, *from))],
            ),
            EventKind::Storylet { def, place, .. } => {
                let tpl = self
                    .t
                    .storylets
                    .get(usize::from(*def))
                    .map_or("?", String::as_str);
                let a = e.participants.first().map_or(String::new(), |p| {
                    format!("{} {}", self.t.name(p.given), self.t.name(p.family))
                });
                let b = e.participants.get(1).map_or(String::new(), |p| {
                    format!("{} {}", self.t.name(p.given), self.t.name(p.family))
                });
                TextBundle::render(tpl, &a, &b, self.place(*place), e.id.0)
            }
            EventKind::Moved { person, from, to } => self.fill(
                "text.tales.moved",
                e,
                &[
                    ("a", self.who(e, *person)),
                    ("from", self.place(*from).into()),
                    ("to", self.place(*to).into()),
                ],
            ),
            EventKind::RoleChanged { person, role } => match role {
                Some(r) => self.fill(
                    "text.tales.role",
                    e,
                    &[
                        ("a", self.who(e, *person)),
                        (
                            "role",
                            self.t
                                .roles
                                .get(usize::from(*r))
                                .cloned()
                                .unwrap_or_default(),
                        ),
                    ],
                ),
                None => self.fill("text.tales.role_lost", e, &[("a", self.who(e, *person))]),
            },
            EventKind::RelationshipChanged { a, b, affinity } => self.fill(
                if *affinity >= 0 {
                    "text.tales.bond"
                } else {
                    "text.tales.enmity"
                },
                e,
                &[("a", self.who(e, *a)), ("b", self.who(e, *b))],
            ),
            EventKind::DirectorIntervened { storylet, .. } => self.fill(
                "text.tales.fate",
                e,
                &[(
                    "a",
                    self.t
                        .storylets
                        .get(usize::from(*storylet))
                        .map(|s| s.replace("{place}", "").trim().to_string())
                        .unwrap_or_default(),
                )],
            ),
            EventKind::CommandRejected { .. } => String::new(),
        }
    }

    /// A dated bullet for event `i`.
    fn line(&mut self, i: usize, indent: &str) {
        let Some(e) = self.events.get(i) else { return };
        let s = self.sentence(e);
        if s.is_empty() {
            return;
        }
        let y = self.year(e);
        self.out
            .push_str(&format!("{indent}- **{y}** {s} <!-- ev:{} -->\n", e.id.0));
    }

    fn prose(&mut self, text: &str, ids: &[u64]) {
        let list: Vec<String> = ids.iter().map(u64::to_string).collect();
        self.out
            .push_str(&format!("{text} <!-- ev:{} -->\n\n", list.join(",")));
    }
}

/// The arcs worth telling in the years `from..=to`: strongest first, at most two of each kind.
#[must_use]
pub fn pick_arcs(arcs: &[Arc], from: u64, to: u64, limit: usize) -> Vec<&Arc> {
    let mut per_kind: BTreeMap<ArcKind, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for a in arcs.iter().filter(|a| (from..=to).contains(&a.from)) {
        let n = per_kind.entry(a.kind).or_default();
        if *n < 2 && out.len() < limit {
            *n += 1;
            out.push(a);
        }
    }
    out
}

/// Render the world report for the events in `db`.
pub fn world_report(
    db: &Path,
    text: &TextBundle,
    opts: &TalesOptions,
) -> Result<String, TalesError> {
    let events = load(db)?;
    Ok(render_world_report(&events, text, opts))
}

/// Render the world report from events already in memory.
#[must_use]
pub fn render_world_report(
    events: &[DomainEvent],
    text: &TextBundle,
    opts: &TalesOptions,
) -> String {
    let tpy = u64::from(text.days_per_year.max(1)) * DAY;
    let mut w = Writer {
        t: text,
        events,
        tpy,
        out: String::new(),
    };
    let arcs = detect_arcs(events, tpy);
    let last_year = events.last().map_or(1, |e| w.year(e));
    let first_year = events.first().map_or(1, |e| w.year(e));
    w.out.push_str(&format!("# {}\n\n", text.world_name));
    let sub = text
        .text("text.tales.subtitle")
        .replace("{from}", &first_year.to_string())
        .replace("{to}", &last_year.to_string());
    w.out.push_str(&format!("*{sub}*\n\n"));
    if events.is_empty() {
        w.out
            .push_str(&format!("{}\n", text.text("text.tales.empty")));
        return w.out;
    }
    let (mut births, mut deaths) = (0u64, 0u64);
    for e in events {
        match e.kind {
            EventKind::Born { .. } => births += 1,
            EventKind::Died { .. } => deaths += 1,
            _ => {}
        }
    }
    let ids: Vec<u64> = vec![
        events.first().map_or(0, |e| e.id.0),
        events.last().map_or(0, |e| e.id.0),
    ];
    let shown: usize = {
        let (mut n, mut y) = (0usize, first_year);
        while y <= last_year {
            n += pick_arcs(
                &arcs,
                y,
                (y + u64::from(opts.era_years.max(1)) - 1).min(last_year),
                opts.arcs_per_era,
            )
            .len();
            y += u64::from(opts.era_years.max(1));
        }
        n
    };
    let total = text
        .text("text.tales.total")
        .replace("{births}", &births.to_string())
        .replace("{deaths}", &deaths.to_string())
        .replace("{arcs}", &shown.to_string());
    w.out
        .push_str(&format!("## {}\n\n", text.text("text.tales.overview")));
    w.prose(&total, &ids);

    // Eras.
    let era_len = u64::from(opts.era_years.max(1));
    let mut era_start = first_year;
    while era_start <= last_year {
        let era_end = (era_start + era_len - 1).min(last_year);
        let in_era: Vec<usize> = (0..events.len())
            .filter(|&i| {
                events
                    .get(i)
                    .is_some_and(|e| (era_start..=era_end).contains(&w.year(e)))
            })
            .collect();
        if let (Some(&lo), Some(&hi)) = (in_era.first(), in_era.last()) {
            let (b, d) = in_era.iter().fold((0u64, 0u64), |(b, d), &i| {
                match events.get(i).map(|e| &e.kind) {
                    Some(EventKind::Born { .. }) => (b + 1, d),
                    Some(EventKind::Died { .. }) => (b, d + 1),
                    _ => (b, d),
                }
            });
            let ev_range = |lo: usize, hi: usize| -> Vec<u64> {
                vec![
                    events.get(lo).map_or(0, |e| e.id.0),
                    events.get(hi).map_or(0, |e| e.id.0),
                ]
            };
            w.out.push_str(&format!(
                "## {}\n\n",
                text.text("text.tales.era")
                    .replace("{from}", &era_start.to_string())
                    .replace("{to}", &era_end.to_string())
            ));
            let summary = text
                .text("text.tales.era_summary")
                .replace("{births}", &b.to_string())
                .replace("{deaths}", &d.to_string());
            w.prose(&summary, &ev_range(lo, hi));
            // Arcs of this era.
            let era_arcs = pick_arcs(&arcs, era_start, era_end, opts.arcs_per_era);
            if !era_arcs.is_empty() {
                w.out
                    .push_str(&format!("### {}\n\n", text.text("text.tales.arcs")));
                for a in era_arcs {
                    w.out
                        .push_str(&format!("**{}**\n\n", text.text(a.kind.key())));
                    for &i in &a.events {
                        w.line(i, "");
                    }
                    w.out.push('\n');
                }
            }
            // Notable events not already told as part of an arc.
            let told: Vec<usize> = pick_arcs(&arcs, era_start, era_end, opts.arcs_per_era)
                .into_iter()
                .flat_map(|a| a.events.iter().copied())
                .collect();
            let mut notable: Vec<usize> = in_era
                .iter()
                .copied()
                .filter(|i| {
                    !told.contains(i)
                        && events.get(*i).is_some_and(|e| {
                            e.importance >= opts.notable_importance
                                && !matches!(e.kind, EventKind::CommandRejected { .. })
                        })
                })
                .collect();
            notable.sort_by(|&a, &b| {
                let (ia, ib) = (
                    events.get(a).map_or(0, |e| e.importance),
                    events.get(b).map_or(0, |e| e.importance),
                );
                ib.cmp(&ia).then(a.cmp(&b))
            });
            notable.truncate(opts.notable_per_era);
            notable.sort_unstable();
            if !notable.is_empty() {
                w.out
                    .push_str(&format!("### {}\n\n", text.text("text.tales.notable")));
                for i in notable {
                    w.line(i, "");
                }
                w.out.push('\n');
            }
        }
        era_start = era_end + 1;
    }

    // Fates: the most eventful people who died.
    let mut weight: BTreeMap<PersonId, u64> = BTreeMap::new();
    for e in events {
        if matches!(
            e.kind,
            EventKind::Born { .. } | EventKind::ComingOfAge { .. }
        ) {
            continue;
        }
        for p in &e.participants {
            *weight.entry(p.person).or_default() += u64::from(e.importance);
        }
    }
    let mut fates: Vec<(u64, usize)> = events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match &e.kind {
            EventKind::Died { person, .. } => weight.get(person).map(|w| (*w, i)),
            _ => None,
        })
        .collect();
    fates.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    fates.truncate(10);
    if !fates.is_empty() {
        w.out
            .push_str(&format!("## {}\n\n", text.text("text.tales.fates")));
        for (_, i) in fates {
            w.line(i, "");
        }
        w.out.push('\n');
    }
    // Epilogue.
    let last = events.last().map_or(0, |e| e.id.0);
    w.out
        .push_str(&format!("## {}\n\n", text.text("text.tales.epilogue")));
    let epi = text
        .text("text.tales.epilogue_text")
        .replace("{year}", &last_year.to_string())
        .replace("{events}", &events.len().to_string());
    w.prose(&epi, &[events.first().map_or(0, |e| e.id.0), last]);
    w.out
}

/// Lines of prose in a report that lack a source comment (for tests and CI). Headings, blank
/// lines and the italic subtitle are exempt.
#[must_use]
pub fn unsourced_lines(report: &str) -> Vec<String> {
    report
        .lines()
        .filter(|l| {
            let t = l.trim();
            !(t.is_empty()
                || t.starts_with('#')
                || (t.starts_with('*')
                    && t.ends_with('*')
                    && !t.starts_with("**")
                    && !t.starts_with("- "))
                || (t.starts_with("**") && t.ends_with("**")))
        })
        .filter(|l| {
            let Some(start) = l.rfind("<!-- ev:") else {
                return true;
            };
            let ids = l[start + 8..].trim_end_matches("-->").trim();
            ids.is_empty() || !ids.chars().all(|c| c.is_ascii_digit() || c == ',')
        })
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ie_protocol::{EventId, Participant, ParticipantRole};
    use ie_types::{NameId, SimTime};

    fn part(id: u64) -> Participant {
        Participant {
            person: PersonId(id),
            role: ParticipantRole::Actor,
            given: NameId(0),
            family: NameId(0),
        }
    }

    fn bundle() -> TextBundle {
        let mut t = TextBundle {
            world_name: "Test".into(),
            days_per_year: 365,
            names: vec!["Ann".into()],
            stages: vec![],
            traits: vec![],
            genes: vec![],
            locations: vec!["Town".into()],
            symbols: vec![],
            needs: vec![],
            actions: vec![],
            goals: vec![],
            roles: vec![],
            storylets: vec![],
            causes: vec![],
            text: BTreeMap::new(),
        };
        for (k, v) in [
            ("text.tales.subtitle", "Years {from}-{to}"),
            ("text.tales.overview", "Overview"),
            (
                "text.tales.total",
                "{births} born, {deaths} died, {arcs} arcs.",
            ),
            ("text.tales.era", "Years {from}-{to}"),
            ("text.tales.era_summary", "{births} born, {deaths} died."),
            ("text.tales.partnered", "{a} and {b} wed."),
            ("text.tales.died", "{a} died aged {age} of {cause}."),
            ("text.cause.aging", "age"),
            ("text.tales.arc.romance", "Romance"),
            ("text.tales.epilogue", "Epilogue"),
            ("text.tales.epilogue_text", "Year {year}, {events} events."),
            ("text.tales.arcs", "Arcs"),
        ] {
            t.text.insert(k.into(), v.into());
        }
        t
    }

    fn ev(id: u64, t: u64, kind: EventKind, who: &[u64]) -> DomainEvent {
        DomainEvent {
            id: EventId(id),
            time: SimTime(t),
            importance: 50,
            kind,
            participants: who.iter().map(|w| part(*w)).collect(),
            causes: vec![],
        }
    }

    fn sample() -> Vec<DomainEvent> {
        vec![
            ev(
                1,
                0,
                EventKind::Partnered {
                    a: PersonId(1),
                    b: PersonId(2),
                },
                &[1, 2],
            ),
            ev(
                2,
                10 * 365 * DAY,
                EventKind::Died {
                    person: PersonId(1),
                    cause: DeathCause::Aging,
                    age_years: 60,
                },
                &[1],
            ),
        ]
    }

    #[test]
    fn romance_and_loss_is_found() {
        let arcs = detect_arcs(&sample(), 365 * DAY);
        assert_eq!(arcs.len(), 1);
        assert_eq!(arcs[0].kind, ArcKind::RomanceAndLoss);
    }

    #[test]
    fn every_line_has_sources_and_output_is_stable() {
        let r1 = render_world_report(&sample(), &bundle(), &TalesOptions::default());
        let r2 = render_world_report(&sample(), &bundle(), &TalesOptions::default());
        assert_eq!(r1, r2);
        assert!(
            unsourced_lines(&r1).is_empty(),
            "{:?}\n{r1}",
            unsourced_lines(&r1)
        );
        assert!(r1.contains("<!-- ev:1 -->") && r1.contains("<!-- ev:2 -->"));
    }

    #[test]
    fn unsourced_prose_is_flagged() {
        assert_eq!(unsourced_lines("# T\n\nInvented fact.\n").len(), 1);
    }
}
