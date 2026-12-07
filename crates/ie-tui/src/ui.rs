//! Drawing. Sixteen ANSI colors and double-line boxes.

use ie_protocol::{AncestorNode, PersonCardView, PersonRow, TreeNode, View, ViewRequest, ViewSet};
use ie_types::{PersonId, SimTime};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

use crate::app::{Mode, Model, Screen};
use crate::fmt;

const FRAME: Color = Color::Cyan;
const DIM: Color = Color::DarkGray;

fn block(title: String) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Double)
        .border_style(Style::new().fg(FRAME))
        .title(title)
}

/// Date text for an event time, from its offset to the clock's current date.
pub fn date_of(model: &Model, views: &ViewSet, t: SimTime) -> String {
    let d = views.clock.date;
    let year_len = u64::from(model.text.days_per_year.max(1));
    let days_back = views.clock.time.saturating_since(t) / ie_types::DAY;
    let doy = u64::from(d.day_of_year);
    let (year, day_of_year) = if days_back <= doy {
        (u64::from(d.year), doy - days_back)
    } else {
        let diff = days_back - doy;
        let years_back = diff.div_ceil(year_len);
        (
            u64::from(d.year).saturating_sub(years_back),
            years_back * year_len - diff,
        )
    };
    format!("Y{} d{:03}", year, day_of_year + 1)
}

/// Flattened family tree: `(person, text, alive)` per line.
pub fn tree_lines(model: &Model, views: &ViewSet) -> Vec<(PersonId, String, bool)> {
    let Some(id) = model.selected else {
        return Vec::new();
    };
    let key = ViewRequest::FamilyTree {
        root: id,
        up: 2,
        down: 3,
    };
    let Some(View::FamilyTree(Some(tree))) = views.get(&key) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    ancestor_lines(model, &tree.ancestors, 0, "", &mut out);
    out.push((id, String::from("─── descendants ───"), true));
    node_lines(model, &tree.descendants, "", true, &mut out);
    out
}

fn label(model: &Model, r: &PersonRow) -> String {
    let dead = if r.alive { "" } else { "† " };
    format!(
        "{dead}{} {} ({}, {})",
        fmt::row_name(&model.text, r),
        fmt::sex_glyph(r.sex),
        r.age_years,
        fmt::stage_name(&model.text, r.stage)
    )
}

fn ancestor_lines(
    model: &Model,
    n: &AncestorNode,
    depth: usize,
    tag: &str,
    out: &mut Vec<(PersonId, String, bool)>,
) {
    if depth > 0 {
        out.push((
            n.person.id,
            format!("{}{tag}{}", "  ".repeat(depth - 1), label(model, &n.person)),
            n.person.alive,
        ));
    }
    if let Some(f) = &n.father {
        ancestor_lines(model, f, depth + 1, "father: ", out);
    }
    if let Some(m) = &n.mother {
        ancestor_lines(model, m, depth + 1, "mother: ", out);
    }
}

fn node_lines(
    model: &Model,
    n: &TreeNode,
    prefix: &str,
    last: bool,
    out: &mut Vec<(PersonId, String, bool)>,
) {
    let branch = if prefix.is_empty() {
        ""
    } else if last {
        "└─ "
    } else {
        "├─ "
    };
    let partner = n
        .partner
        .as_ref()
        .map_or(String::new(), |p| format!("  ♥ {}", label(model, p)));
    out.push((
        n.person.id,
        format!("{prefix}{branch}{}{partner}", label(model, &n.person)),
        n.person.alive,
    ));
    let child_prefix = if prefix.is_empty() {
        String::from(" ")
    } else {
        format!("{prefix}{}", if last { "   " } else { "│  " })
    };
    let count = n.children.len();
    for (i, c) in n.children.iter().enumerate() {
        node_lines(model, c, &child_prefix, i + 1 == count, out);
    }
}

fn header(model: &Model, views: &ViewSet) -> String {
    let c = &views.clock;
    let state = if c.paused {
        "❚❚ paused".to_string()
    } else {
        format!("▶ {}", fmt::speed_text(c.speed))
    };
    format!(
        " Ingladibus ═ {} ═ {} ═ {state} (eff. {}d/s) ",
        model.text.world_name,
        fmt::clock_text(&model.text, c),
        c.effective_days_per_second
    )
}

/// Draw the whole screen.
pub fn draw(f: &mut Frame, model: &Model, views: &ViewSet) {
    let area = f.area();
    let [top, body, log, bar] = Layout::vertical([
        Constraint::Length(4),
        Constraint::Min(8),
        Constraint::Length(
            if matches!(model.screen, Screen::History | Screen::Why | Screen::Legend) {
                0
            } else {
                7
            },
        ),
        Constraint::Length(1),
    ])
    .areas(area);
    draw_top(f, top, model, views);
    match model.screen {
        Screen::People => draw_people(f, body, model, views),
        Screen::Family => draw_family(f, body, model, views),
        Screen::History => draw_history(f, body, model),
        Screen::Why => draw_why(f, body, model, views),
        Screen::Places => draw_places(f, body, model, views),
        Screen::Legend => draw_legend(f, body, model, views),
    }
    if !matches!(model.screen, Screen::History | Screen::Why | Screen::Legend) {
        draw_log(f, log, model);
    }
    draw_bar(f, bar, model);
    if let Some(p) = model.prompt(views) {
        draw_prompt(f, area, model, &p);
    }
    if model.help {
        draw_help(f, area);
    }
}

fn draw_prompt(f: &mut Frame, area: Rect, model: &Model, p: &ie_protocol::ChoicePrompt) {
    let t = &model.text;
    let w = 70.min(area.width);
    let h = (p.options.len() as u16 + 5).min(area.height);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let story = t
        .storylets
        .get(usize::from(p.storylet))
        .map_or("?", String::as_str);
    let mut lines = vec![Line::styled(
        story.replace("{place}", ""),
        Style::new().fg(Color::Yellow),
    )];
    if let Some(o) = p.other {
        lines.push(Line::from(format!("with person {}", o.0)));
    }
    for (i, key) in p.options.iter().enumerate() {
        lines.push(Line::from(format!("  [{}] {}", i + 1, t.text(key))));
    }
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(lines).block(block(" YOUR CHOICE ".into())),
        r,
    );
}

fn draw_why(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let t = &model.text;
    let view = model
        .selected
        .and_then(|id| match views.get(&ViewRequest::Explain(id)) {
            Some(View::Explain(Some(e))) => Some(e),
            _ => None,
        });
    let mut lines = Vec::new();
    match view {
        None => lines.push(Line::from("Select a person (P), then press W.")),
        Some(e) => {
            lines.push(Line::styled(
                format!(
                    "{} — {}",
                    fmt::row_name(t, &e.person),
                    if e.recomputed {
                        "what they would do now"
                    } else {
                        "last decision"
                    }
                ),
                Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            ));
            for (i, o) in e.options.iter().enumerate() {
                let mark = if e.chosen == Some(i) { "►" } else { " " };
                let target = o.target.map_or(String::new(), |p| format!(" → {}", p.0));
                lines.push(Line::from(format!(
                    "{mark} {:<20}{target} score {:>4} bonus {:>+5}",
                    t.actions
                        .get(usize::from(o.action))
                        .map_or("?", String::as_str),
                    o.score,
                    o.bonus
                )));
                for (label, raw, out) in &o.factors {
                    lines.push(Line::styled(
                        format!("      {label:<24} input {raw:>5} → {out:>5}"),
                        Style::new().fg(DIM),
                    ));
                }
            }
            lines.push(Line::from(format!("roll {}", e.roll)));
        }
    }
    f.render_widget(Paragraph::new(lines).block(block(" WHY? ".into())), area);
}

fn draw_places(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let t = &model.text;
    let mut lines = vec![Line::styled(
        format!(
            "{:<16}{:>6}{:>8}{:>7}{:>7}  modifiers",
            "place", "pop", "food", "price", "prosp"
        ),
        Style::new().fg(Color::Cyan),
    )];
    if let Some(View::Places(ps)) = views.get(&ViewRequest::Places) {
        for p in ps {
            let mods: Vec<&str> = p
                .modifiers
                .iter()
                .map(|m| t.symbols.get(*m as usize).map_or("?", String::as_str))
                .collect();
            lines.push(Line::from(format!(
                "{:<16}{:>6}{:>8}{:>7}{:>7}  {}",
                fmt::location_name(t, p.id),
                p.population,
                p.food,
                p.food_price,
                p.prosperity,
                mods.join(", ")
            )));
        }
    }
    f.render_widget(Paragraph::new(lines).block(block(" PLACES ".into())), area);
}

fn draw_legend(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let mut lines = Vec::new();
    if let Some(id) = model.selected
        && let Some(View::Legend(evs)) = views.get(&ViewRequest::Legend(id))
    {
        for e in evs {
            lines.push(Line::from(format!(
                "{}  {}",
                date_of(model, views, e.time),
                fmt::event_text(&model.text, e)
            )));
        }
    }
    if lines.is_empty() {
        lines.push(Line::from("Nothing recorded (or no one selected)."));
    }
    f.render_widget(Paragraph::new(lines).block(block(" LEGEND ".into())), area);
}

fn draw_top(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let summary = views.views.iter().find_map(|(_, v)| {
        if let View::Summary(s) = v {
            Some(s)
        } else {
            None
        }
    });
    let stats = summary.map_or_else(String::new, |s| {
        format!(
            "Population {}  (children {}, partnered {}, pregnant {})  Households {}  This year: +{} born, -{} died  Generations {}",
            s.population, s.children, s.partnered, s.pregnant, s.households, s.births_this_year, s.deaths_this_year, s.max_generation
        )
    });
    let tabs = |s: Screen, name: &'static str| {
        let on = model.screen == s;
        Span::styled(
            name,
            if on {
                Style::new().fg(Color::Black).bg(Color::Cyan)
            } else {
                Style::new().fg(Color::Gray)
            },
        )
    };
    let lines = vec![
        Line::from(vec![
            tabs(Screen::People, " [P]eople "),
            Span::raw(" "),
            tabs(Screen::Family, " [F]amily "),
            Span::raw(" "),
            tabs(Screen::Why, " [W]hy "),
            Span::raw(" "),
            tabs(Screen::Legend, " Le[g]end "),
            Span::raw(" "),
            tabs(Screen::Places, " [L] Places "),
            Span::raw(" "),
            tabs(Screen::History, " [H]istory "),
        ]),
        Line::from(Span::styled(stats, Style::new().fg(Color::White))),
    ];
    f.render_widget(
        Paragraph::new(lines).block(block(header(model, views))),
        area,
    );
}

fn person_style(r: &PersonRow) -> Style {
    if r.alive {
        Style::new().fg(Color::Gray)
    } else {
        Style::new().fg(DIM)
    }
}

fn draw_people(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(48), Constraint::Percentage(52)]).areas(area);
    let rows = model.rows(views);
    let inner_h = usize::from(left.height.saturating_sub(2));
    let start = model
        .cursor
        .saturating_sub(inner_h / 2)
        .min(rows.len().saturating_sub(inner_h));
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(start)
        .take(inner_h)
        .map(|(i, r)| {
            let mark = if i == model.cursor { "▸" } else { " " };
            let text = format!(
                "{mark}{:<24} {} {:>3} {:<7}{}",
                fmt::row_name(&model.text, r),
                fmt::sex_glyph(r.sex),
                r.age_years,
                fmt::stage_name(&model.text, r.stage),
                if r.partner.is_some() { " ♥" } else { "" }
            );
            let style = if i == model.cursor {
                person_style(r).add_modifier(Modifier::REVERSED)
            } else {
                person_style(r)
            };
            Line::styled(text, style)
        })
        .collect();
    let title = if model.search.is_empty() {
        format!(" PEOPLE ({}) ", rows.len())
    } else {
        format!(" PEOPLE matching \"{}\" ({}) ", model.search, rows.len())
    };
    f.render_widget(Paragraph::new(lines).block(block(title)), left);
    draw_card(f, right, model, views);
}

fn card_lines(model: &Model, c: &PersonCardView) -> Vec<Line<'static>> {
    let t = &model.text;
    let r = &c.row;
    let mut v = Vec::new();
    let name_style = Style::new()
        .fg(if r.alive {
            Color::Yellow
        } else {
            Color::DarkGray
        })
        .add_modifier(Modifier::BOLD);
    v.push(Line::from(Span::styled(
        format!("{}{}", if r.alive { "" } else { "† " }, fmt::row_name(t, r)),
        name_style,
    )));
    v.push(Line::from(format!(
        "{} {}, age {}, {} (id {}, generation {})",
        fmt::sex_glyph(r.sex),
        fmt::stage_name(t, r.stage),
        r.age_years,
        if r.alive { "alive" } else { "dead" },
        r.id.0,
        r.generation
    )));
    if let Some((_, cause)) = c.died {
        v.push(Line::styled(
            format!("Died of {}", fmt::cause_text(t, cause)),
            Style::new().fg(Color::Red),
        ));
    } else {
        v.push(Line::from(format!(
            "Lives at {}, household of {}, money {}",
            fmt::location_name(t, c.location),
            c.household_size,
            c.money.0
        )));
    }
    if c.pregnant_until.is_some() {
        v.push(Line::styled(
            "Expecting a child",
            Style::new().fg(Color::Magenta),
        ));
    }
    let name_of = |p: &Option<PersonRow>| {
        p.as_ref().map_or_else(
            || "unknown".to_string(),
            |p| format!("{} ({}) [id {}]", fmt::row_name(t, p), p.age_years, p.id.0),
        )
    };
    v.push(Line::from(""));
    v.push(Line::from(format!("Mother   {}", name_of(&c.mother))));
    v.push(Line::from(format!("Father   {}", name_of(&c.father))));
    v.push(Line::from(format!(
        "Partner  {}",
        if c.partner.is_some() {
            name_of(&c.partner)
        } else {
            "none".into()
        }
    )));
    let alive = c.children.iter().filter(|x| x.alive).count();
    v.push(Line::from(format!(
        "Children {} ({} alive)",
        c.children.len(),
        alive
    )));
    v.push(Line::from(""));
    v.push(Line::styled("Traits", Style::new().fg(Color::Cyan)));
    for (i, val) in c.traits.iter().enumerate() {
        let n = usize::from(val.get() / 100).min(10);
        let bar = format!("{}{}", "█".repeat(n), "░".repeat(10 - n));
        v.push(Line::from(format!(
            "  {:<14}{bar} {:>4}",
            t.traits.get(i).map_or("?", String::as_str),
            val.get()
        )));
    }
    v.push(Line::styled(
        "Genes (allele pairs)",
        Style::new().fg(Color::Cyan),
    ));
    for (i, (a, b)) in c.genes.iter().enumerate() {
        v.push(Line::from(format!(
            "  {:<26}{a:>4} {b:>4}",
            t.genes.get(i).map_or("?", String::as_str)
        )));
    }
    v.push(Line::from(format!(
        "Role {}  skill {}  reputation {}",
        c.occupation
            .and_then(|r| t.roles.get(usize::from(r)))
            .map_or("none", String::as_str),
        c.skill.get(),
        c.reputation
    )));
    if let Some(a) = &c.activity {
        v.push(Line::from(format!(
            "Doing: {}",
            t.actions
                .get(usize::from(a.action))
                .map_or("?", String::as_str)
        )));
    }
    if !c.needs.is_empty() {
        let n: Vec<String> = c
            .needs
            .iter()
            .map(|(i, p)| {
                format!(
                    "{} {}",
                    t.needs.get(usize::from(*i)).map_or("?", String::as_str),
                    p.get()
                )
            })
            .collect();
        v.push(Line::from(format!("Needs: {}", n.join(", "))));
    }
    if !c.goals.is_empty() {
        let g: Vec<&str> = c
            .goals
            .iter()
            .map(|i| t.goals.get(usize::from(*i)).map_or("?", String::as_str))
            .collect();
        v.push(Line::from(format!("Goals: {}", g.join(", "))));
    }
    v.push(Line::from(format!(
        "Health {}  Inbreeding burden {}",
        c.health.get(),
        c.frailty.get()
    )));
    v
}

fn draw_card(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let card = model
        .selected
        .and_then(|id| match views.get(&ViewRequest::PersonCard(id)) {
            Some(View::PersonCard(Some(c))) => Some(c),
            _ => None,
        });
    let lines = card.map_or_else(
        || vec![Line::from("No one selected")],
        |c| card_lines(model, c),
    );
    f.render_widget(Paragraph::new(lines).block(block(" PERSON ".into())), area);
}

fn draw_family(f: &mut Frame, area: Rect, model: &Model, views: &ViewSet) {
    let lines = tree_lines(model, views);
    let inner_h = usize::from(area.height.saturating_sub(2));
    let start = model
        .tree_cursor
        .saturating_sub(inner_h / 2)
        .min(lines.len().saturating_sub(inner_h));
    let shown: Vec<Line> = lines
        .iter()
        .enumerate()
        .skip(start)
        .take(inner_h)
        .map(|(i, (id, text, alive))| {
            let root = Some(*id) == model.selected;
            let mut style = Style::new().fg(if *alive {
                if root { Color::Yellow } else { Color::Green }
            } else {
                DIM
            });
            if i == model.tree_cursor {
                style = style.add_modifier(Modifier::REVERSED);
            }
            Line::styled(text.clone(), style)
        })
        .collect();
    f.render_widget(
        Paragraph::new(shown).block(block(
            " FAMILY TREE (up 2, down 3) — Enter: re-root, living green, dead dimmed † ".into(),
        )),
        area,
    );
}

fn log_line(l: &crate::app::LogLine) -> Line<'static> {
    let color = match l.importance {
        50.. => Color::Red,
        40..=49 => Color::Magenta,
        30..=39 => Color::Green,
        20..=29 => Color::Cyan,
        _ => DIM,
    };
    Line::from(vec![
        Span::styled(format!("{}  ", l.when), Style::new().fg(DIM)),
        Span::styled(l.text.clone(), Style::new().fg(color)),
    ])
}

fn draw_log(f: &mut Frame, area: Rect, model: &Model) {
    let h = usize::from(area.height.saturating_sub(2));
    let skip = model.log.len().saturating_sub(h);
    let lines: Vec<Line> = model.log.iter().skip(skip).map(log_line).collect();
    f.render_widget(
        Paragraph::new(lines).block(block(" RECENT EVENTS ".into())),
        area,
    );
}

fn draw_history(f: &mut Frame, area: Rect, model: &Model) {
    let h = usize::from(area.height.saturating_sub(2));
    let end = model.log.len().saturating_sub(model.history_scroll);
    let start = end.saturating_sub(h);
    let lines: Vec<Line> = model
        .log
        .iter()
        .skip(start)
        .take(end - start)
        .map(log_line)
        .collect();
    f.render_widget(
        Paragraph::new(lines).block(block(format!(
            " HISTORY (last {} events kept) — k/j scroll ",
            model.log.len()
        ))),
        area,
    );
}

fn draw_bar(f: &mut Frame, area: Rect, model: &Model) {
    let (text, style) = match &model.mode {
        Mode::Search => (format!("/{}█", model.search), Style::new().fg(Color::Yellow)),
        Mode::Command(c) => (format!(":{c}█"), Style::new().fg(Color::Yellow)),
        Mode::ConfirmQuit => ("Save before quitting?  [y] save and quit   [n] quit without saving   [any other key] cancel".to_string(), Style::new().fg(Color::Black).bg(Color::Yellow)),
        Mode::Normal => match &model.notice {
            Some(n) => (n.clone(), Style::new().fg(Color::Green)),
            None => ("Space pause  1-5 speed  . day  , hour  j/k move  Enter tree  Tab screen  / search  : command  ? help  q quit".to_string(), Style::new().fg(Color::Gray)),
        },
    };
    f.render_widget(Paragraph::new(text).style(style), area);
}

fn draw_help(f: &mut Frame, area: Rect) {
    let w = 62.min(area.width);
    let h = 17.min(area.height);
    let r = Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    );
    let text = vec![
        "Space        pause / resume",
        "1 2 3 4 5    speed x1 x10 x100 x1000 MAX",
        ".   ,        step one day / one hour (pauses)",
        "j k PgUp/Dn  move in the list, tree or history",
        "Enter        open family tree / re-root on a relative",
        "Tab P F H    switch screen",
        "/            filter by name (living and dead); Esc clears",
        ":  commands: save goto possess unpossess nudge watch wq",
        "q            quit (asks whether to save)",
        "",
        "Years are 360 days. x1 is one simulated day per second.",
        "Press any key to close.",
    ]
    .into_iter()
    .map(Line::from)
    .collect::<Vec<_>>();
    f.render_widget(Clear, r);
    f.render_widget(Paragraph::new(text).block(block(" HELP ".into())), r);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ie_protocol::{ClockView, PeopleSort, Sex, Speed};
    use ie_types::{CalDate, NameId, StageId};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn views() -> ViewSet {
        let row = |id: u64, alive: bool| PersonRow {
            id: PersonId(id),
            given: NameId(0),
            family: NameId(1),
            sex: Sex::Female,
            age_years: 30,
            stage: StageId(3),
            alive,
            partner: None,
            generation: 0,
        };
        ViewSet {
            version: 1,
            clock: ClockView {
                time: SimTime(1_000_000),
                date: CalDate {
                    year: 52,
                    month: 3,
                    day: 4,
                    hour: 5,
                    minute: 6,
                    day_of_year: 63,
                },
                speed: Speed::X100,
                paused: false,
                effective_days_per_second: 100,
            },
            views: vec![(
                ViewRequest::People {
                    sort: PeopleSort::Age,
                    include_dead: false,
                    limit: 1500,
                },
                View::People(vec![row(1, true), row(2, true), row(3, false)]),
            )],
        }
    }

    fn model() -> Model {
        let mut m = Model::new(ie_protocol::TextBundle {
            world_name: "Test".into(),
            names: vec!["Ana".into(), "Budi".into()],
            stages: vec!["a".into(); 5],
            ..Default::default()
        });
        m.selected = Some(PersonId(1));
        m
    }

    #[test]
    fn renders_without_panicking_at_80x25_and_tiny_sizes() {
        for (w, h) in [(80, 25), (120, 40), (20, 5), (1, 1)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            let m = model();
            t.draw(|f| draw(f, &m, &views())).unwrap();
        }
    }

    fn screen_text(m: &Model, v: &ViewSet) -> String {
        let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
        t.draw(|f| draw(f, m, v)).unwrap();
        let buf = t.backend().buffer().clone();
        buf.content()
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<Vec<_>>()
            .join("")
    }

    #[test]
    fn people_and_family_screens_show_their_content() {
        let mut v = views();
        v.views.push((
            ViewRequest::Summary,
            View::Summary(ie_protocol::SummaryView {
                population: 321,
                ..Default::default()
            }),
        ));
        let row = |id: u64| PersonRow {
            id: PersonId(id),
            given: NameId(0),
            family: NameId(1),
            sex: Sex::Male,
            age_years: 7,
            stage: StageId(1),
            alive: true,
            partner: None,
            generation: 1,
        };
        v.views.push((
            ViewRequest::FamilyTree {
                root: PersonId(1),
                up: 2,
                down: 3,
            },
            View::FamilyTree(Some(Box::new(ie_protocol::TreeView {
                ancestors: AncestorNode {
                    person: row(1),
                    mother: Some(Box::new(AncestorNode {
                        person: row(9),
                        mother: None,
                        father: None,
                    })),
                    father: None,
                },
                descendants: TreeNode {
                    person: row(1),
                    partner: None,
                    children: vec![TreeNode {
                        person: row(5),
                        partner: None,
                        children: vec![],
                    }],
                },
            }))),
        ));
        let mut m = model();
        let text = screen_text(&m, &v);
        assert!(
            text.contains("Population 321") && text.contains("Ana Budi") && text.contains("Test"),
            "{text}"
        );
        m.screen = Screen::Family;
        let text = screen_text(&m, &v);
        assert!(
            text.contains("mother:") && text.contains("└─") && text.contains("FAMILY TREE"),
            "{text}"
        );
    }

    #[test]
    fn keys_map_to_commands() {
        let mut m = model();
        let v = views();
        let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
        assert_eq!(
            m.on_key(key(' '), &v),
            vec![crate::app::Effect::Send(ie_protocol::Command::Pause)]
        );
        assert_eq!(
            m.on_key(key('5'), &v),
            vec![crate::app::Effect::Send(ie_protocol::Command::SetSpeed(
                Speed::Max
            ))]
        );
        assert!(m.on_key(key('q'), &v).is_empty());
        assert_eq!(m.mode, Mode::ConfirmQuit);
        assert_eq!(m.on_key(key('n'), &v), vec![crate::app::Effect::Quit]);
    }

    #[test]
    fn search_filters_by_name() {
        let mut m = model();
        let v = views();
        assert_eq!(m.rows(&v).len(), 3);
        m.search = "zzz".into();
        // The filtered request asks for dead people too, which this fixture does not carry.
        assert!(m.rows(&v).is_empty());
    }
}
