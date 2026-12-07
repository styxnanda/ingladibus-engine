//! Turning ids into words.

use ie_protocol::{ClockView, DeathCause, DomainEvent, EventKind, PersonRow, Sex, TextBundle};
use ie_types::NameId;

pub fn full_name(t: &TextBundle, given: NameId, family: NameId) -> String {
    format!("{} {}", t.name(given), t.name(family))
}

pub fn row_name(t: &TextBundle, r: &PersonRow) -> String {
    full_name(t, r.given, r.family)
}

pub fn sex_glyph(s: Sex) -> char {
    match s {
        Sex::Female => '♀',
        Sex::Male => '♂',
    }
}

pub fn stage_name(t: &TextBundle, id: ie_types::StageId) -> String {
    t.stages
        .get(usize::from(id.0))
        .cloned()
        .unwrap_or_else(|| "?".into())
}

pub fn cause_text(t: &TextBundle, c: DeathCause) -> &str {
    if let DeathCause::Custom(i) = c {
        return t.causes.get(usize::from(i)).map_or("?", String::as_str);
    }
    let key = match c {
        DeathCause::Starvation => "text.cause.starvation",
        DeathCause::Custom(_) => "text.cause.background",
        DeathCause::Aging => "text.cause.aging",
        DeathCause::Background => "text.cause.background",
        DeathCause::Infancy => "text.cause.infancy",
        DeathCause::Childbirth => "text.cause.childbirth",
    };
    t.text(key)
}

pub fn location_name(t: &TextBundle, id: ie_types::LocationId) -> String {
    t.locations
        .get(usize::from(id.0))
        .cloned()
        .unwrap_or_else(|| "?".into())
}

pub fn clock_text(t: &TextBundle, c: &ClockView) -> String {
    let key = format!("text.season.{}", (c.date.month.saturating_sub(1)) / 3);
    let season = t.text(&key);
    format!(
        "Y{} {} {:02}/{:02} {:02}:{:02}",
        c.date.year, season, c.date.month, c.date.day, c.date.hour, c.date.minute
    )
}

pub fn speed_text(s: ie_protocol::Speed) -> &'static str {
    match s {
        ie_protocol::Speed::X1 => "x1",
        ie_protocol::Speed::X10 => "x10",
        ie_protocol::Speed::X100 => "x100",
        ie_protocol::Speed::X1000 => "x1000",
        ie_protocol::Speed::Max => "MAX",
    }
}

fn who(t: &TextBundle, e: &DomainEvent, id: ie_types::PersonId) -> String {
    e.participants
        .iter()
        .find(|p| p.person == id)
        .map_or_else(|| format!("#{}", id.0), |p| full_name(t, p.given, p.family))
}

/// One line of the event log, without the date.
pub fn event_text(t: &TextBundle, e: &DomainEvent) -> String {
    match &e.kind {
        EventKind::Born {
            child,
            mother,
            father,
            at,
        } => {
            let parents = match (mother, father) {
                (Some(m), Some(f)) => format!(" to {} and {}", who(t, e, *m), who(t, e, *f)),
                (Some(m), None) => format!(" to {}", who(t, e, *m)),
                _ => String::new(),
            };
            format!(
                "{} was born{parents} at {}",
                who(t, e, *child),
                location_name(t, *at)
            )
        }
        EventKind::Died {
            person,
            cause,
            age_years,
        } => format!(
            "{} died aged {age_years} of {}",
            who(t, e, *person),
            cause_text(t, *cause)
        ),
        EventKind::ComingOfAge { person } => format!("{} came of age", who(t, e, *person)),
        EventKind::Partnered { a, b } => {
            format!("{} and {} became partners", who(t, e, *a), who(t, e, *b))
        }
        EventKind::Storylet { def, place, .. } => t
            .storylets
            .get(usize::from(*def))
            .map_or("?", String::as_str)
            .replace("{place}", &location_name(t, *place)),
        EventKind::Moved { person, from, to } => format!(
            "{} moved from {} to {}",
            who(t, e, *person),
            location_name(t, *from),
            location_name(t, *to)
        ),
        EventKind::RoleChanged { person, role } => match role {
            Some(r) => format!(
                "{} became {}",
                who(t, e, *person),
                t.roles.get(usize::from(*r)).map_or("?", String::as_str)
            ),
            None => format!("{} left their post", who(t, e, *person)),
        },
        EventKind::RelationshipChanged { a, b, affinity } => format!(
            "{} {} {}",
            who(t, e, *a),
            if *affinity >= 0 {
                "grew devoted to"
            } else {
                "turned against"
            },
            who(t, e, *b)
        ),
        EventKind::DirectorIntervened { storylet, .. } => format!(
            "fate turned: {}",
            t.storylets
                .get(usize::from(*storylet))
                .map_or("?", String::as_str)
        ),
        EventKind::CommandRejected { .. } => "command refused".to_string(),
        EventKind::Inherited { from, to, money } => format!(
            "{} inherited {} from {}",
            who(t, e, *to),
            money.0,
            who(t, e, *from)
        ),
    }
}
