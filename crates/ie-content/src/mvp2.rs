//! Loading the MVP2 content files: needs, actions, roles, goals, storylets, director, economy.
//! Every expression is compiled here, so a bad expression is a load error with a position.

use std::collections::{BTreeMap, BTreeSet};

use ie_expr::{BUILTINS, Ctx, Kind, Op, Program, Symbols, compile_effect, compile_expr};
use serde::Deserialize;

use crate::db::StageDef;
use crate::defs2::{
    ActionDef, Behavior, ChoiceDef, Consideration, Curve, DirectorDef, EconomyDef, EventTrigger,
    GoalDef, GoalMethod, Metric, ModifierDef, NeedDef, RoleDef, Scope, StagnationCheck,
    StoryletDef, Trigger,
};
use crate::error::ContentError;
use crate::load::{duration, insert_def, local_part, parse_toml, positive, qualify};

type Files = BTreeMap<String, String>;
type Errors = Vec<ContentError>;

fn ov(o: Option<bool>) -> bool {
    o.unwrap_or(false)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNeeds {
    #[serde(default)]
    need: Vec<RawNeed>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNeed {
    id: String,
    label: Option<String>,
    start: Option<u16>,
    rate: f64,
    urgent: Option<u16>,
    critical: Option<u16>,
    damage: Option<f64>,
    #[serde(rename = "override")]
    override_: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawActions {
    #[serde(default)]
    action: Vec<RawAction>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAction {
    id: String,
    label: Option<String>,
    duration: String,
    requires: Option<String>,
    behavior: Option<String>,
    target: Option<String>,
    need_effects: Option<BTreeMap<String, f64>>,
    effects: Option<Vec<String>>,
    tags: Option<Vec<String>>,
    weight: Option<f64>,
    interruptible: Option<bool>,
    #[serde(default)]
    consideration: Vec<RawConsideration>,
    #[serde(rename = "override")]
    override_: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConsideration {
    input: String,
    label: Option<String>,
    curve: RawCurve,
    weight: Option<f64>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum RawCurve {
    Linear {
        slope: Option<f64>,
        offset: Option<f64>,
    },
    Quadratic {
        exp: Option<u32>,
        slope: Option<f64>,
        offset: Option<f64>,
    },
    Logistic {
        k: f64,
        mid: f64,
    },
    Step {
        at: f64,
        lo: Option<f64>,
        hi: Option<f64>,
    },
    Piecewise {
        points: Vec<[f64; 2]>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoles {
    #[serde(default)]
    role: Vec<RawRole>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRole {
    id: String,
    label: Option<String>,
    wage: i64,
    min_age: Option<String>,
    slots: Option<u32>,
    hereditary: Option<bool>,
    fit: Option<String>,
    #[serde(rename = "override")]
    override_: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGoals {
    #[serde(default)]
    goal: Vec<RawGoal>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGoal {
    id: String,
    label: Option<String>,
    min_age: Option<String>,
    desirability: String,
    satisfied: String,
    #[serde(default)]
    method: Vec<RawMethod>,
    #[serde(rename = "override")]
    override_: Option<bool>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMethod {
    when: String,
    actions: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStorylets {
    #[serde(default)]
    storylet: Vec<RawStorylet>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChronicle {
    importance: u8,
    text: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChoice {
    id: String,
    label: Option<String>,
    utility: String,
    #[serde(default)]
    effects: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStorylet {
    id: String,
    scope: String,
    trigger: String,
    period: Option<String>,
    months: Option<Vec<u16>>,
    on: Option<String>,
    requires: Option<String>,
    weight: Option<String>,
    cooldown: Option<String>,
    tension: Option<i32>,
    #[serde(default)]
    effects: Vec<String>,
    chronicle: Option<RawChronicle>,
    #[serde(default)]
    choices: Vec<RawChoice>,
    #[serde(default)]
    tags: Vec<String>,
    pause_for_player: Option<bool>,
    #[serde(rename = "override")]
    override_: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDirectorFile {
    director: RawDirector,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDirector {
    tick: String,
    base: f64,
    wave_period: String,
    wave_amplitude: f64,
    decay: f64,
    #[serde(default)]
    stagnation_checks: Vec<RawCheck>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCheck {
    metric: String,
    below: Option<f64>,
    above: Option<f64>,
    inject_tags: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEconomyFile {
    food: RawEconomy,
    #[serde(default)]
    modifier: BTreeMap<String, RawModifier>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModifier {
    harvest: Option<f64>,
    prosperity: Option<i32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEconomy {
    ration_per_person_month: i64,
    base_price: i64,
    price_k: f64,
    price_min: i64,
    price_max: i64,
    harvest_per_capita_year: i64,
    harvest_curve: Vec<f64>,
    stock_cap_months: i64,
}

/// Everything MVP2 adds to the content database.
pub(crate) struct Extras {
    pub needs: Vec<NeedDef>,
    pub actions: Vec<ActionDef>,
    pub roles: Vec<RoleDef>,
    pub goals: Vec<GoalDef>,
    pub storylets: Vec<StoryletDef>,
    pub director: DirectorDef,
    pub economy: EconomyDef,
    pub symbols: Symbols,
    pub causes: Vec<String>,
    pub attraction: Program,
    pub desire: Program,
}

struct Cx<'a> {
    errors: &'a mut Errors,
    syms: Symbols,
    file: String,
}

impl Cx<'_> {
    fn err(&mut self, what: &str, msg: impl std::fmt::Display) {
        self.errors
            .push(ContentError::new(&self.file, format!("{what}: {msg}")));
    }

    fn expr(&mut self, what: &str, src: &str, ctx: Ctx, kind: Kind) -> Option<Program> {
        match compile_expr(src, ctx, &mut self.syms, kind) {
            Ok(p) => Some(p),
            Err(e) => {
                self.err(what, format!("{e} in `{src}`"));
                None
            }
        }
    }

    fn effects(&mut self, what: &str, list: &[String], ctx: Ctx) -> Vec<Program> {
        list.iter()
            .filter_map(|s| match compile_effect(s, ctx, &mut self.syms) {
                Ok(p) => Some(p),
                Err(e) => {
                    self.err(what, format!("{e} in `{s}`"));
                    None
                }
            })
            .collect()
    }

    fn sym(&mut self, s: &str) -> u32 {
        self.syms.intern(local_part(s))
    }
}

fn curve(c: RawCurve, cx: &mut Cx<'_>, what: &str) -> Curve {
    match c {
        RawCurve::Linear { slope, offset } => Curve::Linear {
            slope: slope.unwrap_or(1.0),
            offset: offset.unwrap_or(0.0),
        },
        RawCurve::Quadratic { exp, slope, offset } => Curve::Quadratic {
            exp: exp.unwrap_or(2).clamp(1, 8),
            slope: slope.unwrap_or(1.0),
            offset: offset.unwrap_or(0.0),
        },
        RawCurve::Logistic { k, mid } => Curve::Logistic { k, mid },
        RawCurve::Step { at, lo, hi } => Curve::Step {
            at,
            lo: lo.unwrap_or(0.0),
            hi: hi.unwrap_or(1.0),
        },
        RawCurve::Piecewise { mut points } => {
            if points.is_empty() || points.len() > 32 {
                cx.err(what, "a piecewise curve needs 1 to 32 points");
            }
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            Curve::Piecewise(points.into_iter().map(|p| (p[0], p[1])).collect())
        }
    }
}

/// Collect causes and check symbol arguments that must name real definitions.
fn scan(prog: &Program, cx: &mut Cx<'_>, names: &Names, causes: &mut BTreeSet<String>, what: &str) {
    for w in prog.ops.windows(2) {
        let (Op::Sym(s), Op::Call(id, _)) = (w[0], w[1]) else {
            continue;
        };
        let b = &BUILTINS[usize::from(id).min(BUILTINS.len() - 1)];
        let word = cx.syms.name(s).to_owned();
        let (set, label): (Option<&BTreeSet<String>>, &str) = match b.name {
            "need" | "set_need" | "add_need" => (Some(&names.needs), "need"),
            "set_occupation" => (Some(&names.roles), "role"),
            "travel_to" => (Some(&names.places), "place"),
            "goal" => (Some(&names.goals), "goal"),
            "trait" => (Some(&names.traits), "trait"),
            "kill" => {
                causes.insert(word);
                continue;
            }
            _ => continue,
        };
        if let Some(set) = set
            && !set.contains(&word)
        {
            cx.err(what, format!("unknown {label} \"{word}\""));
        }
    }
    // spawn_storylet('id', ...): the symbol right after the world root.
    for w in prog.ops.windows(2) {
        if let (Op::Root(ie_expr::Root::World), Op::Sym(s)) = (w[0], w[1]) {
            let word = cx.syms.name(s).to_owned();
            if !names.storylets.contains(&word) {
                cx.err(what, format!("unknown storylet \"{word}\""));
            }
        }
    }
}

struct Names {
    needs: BTreeSet<String>,
    roles: BTreeSet<String>,
    places: BTreeSet<String>,
    goals: BTreeSet<String>,
    traits: BTreeSet<String>,
    storylets: BTreeSet<String>,
}

fn dur(dpy: u32, s: &str, file: &str, what: &str, errors: &mut Errors) -> u64 {
    duration(dpy, s, file, what, errors)
}

/// Load all MVP2 files. `order` is the pack load order.
#[allow(clippy::too_many_lines)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn load(
    order: &[String],
    sources: &BTreeMap<String, Files>,
    dpy: u32,
    stages: &[StageDef],
    places: &[String],
    trait_ids: &[String],
    attraction_src: Option<(String, String)>,
    desire_src: Option<(String, String)>,
    errors: &mut Errors,
) -> Extras {
    let mut cx = Cx {
        errors,
        syms: Symbols::default(),
        file: String::new(),
    };
    // Words every program may compare against.
    for s in stages {
        cx.sym(&s.id);
    }
    for w in ["female", "male", "spring", "summer", "autumn", "winter"] {
        cx.syms.intern(w);
    }

    // ---- needs ----
    let mut need_defs: BTreeMap<String, (String, NeedDef)> = BTreeMap::new();
    for pack in order {
        let Some(text) = sources.get(pack).and_then(|f| f.get("needs.toml")) else {
            continue;
        };
        let file = format!("{pack}:needs.toml");
        cx.file.clone_from(&file);
        let Some(raw) = parse_toml::<RawNeeds>(&file, text, cx.errors) else {
            continue;
        };
        for n in raw.need {
            let Some(full) = qualify(pack, &n.id, &file, cx.errors) else {
                continue;
            };
            let def = NeedDef {
                label: n
                    .label
                    .unwrap_or_else(|| format!("text.need.{}", local_part(&full))),
                id: full.clone(),
                start: n.start.unwrap_or(0).min(1000),
                rate: n.rate.round().clamp(-100_000.0, 100_000.0) as i32,
                urgent: n.urgent.unwrap_or(700).min(1000),
                critical: n.critical.unwrap_or(950).min(1000),
                damage: n.damage.unwrap_or(0.0).round().clamp(0.0, 1000.0) as i32,
            };
            insert_def(
                &mut need_defs,
                full,
                pack,
                def,
                ov(n.override_),
                &file,
                cx.errors,
            );
        }
    }
    let needs: Vec<NeedDef> = need_defs.into_values().map(|(_, d)| d).collect();
    let need_index: BTreeMap<String, usize> = needs
        .iter()
        .enumerate()
        .map(|(i, n)| (local_part(&n.id).to_owned(), i))
        .collect();

    // ---- roles ----
    let mut role_defs: BTreeMap<String, (String, RoleDef)> = BTreeMap::new();
    for pack in order {
        let Some(text) = sources.get(pack).and_then(|f| f.get("roles.toml")) else {
            continue;
        };
        let file = format!("{pack}:roles.toml");
        let Some(raw) = parse_toml::<RawRoles>(&file, text, cx.errors) else {
            continue;
        };
        for r in raw.role {
            let Some(full) = qualify(pack, &r.id, &file, cx.errors) else {
                continue;
            };
            let what = format!("role \"{full}\"");
            cx.file.clone_from(&file);
            let fit = cx.expr(
                &what,
                r.fit.as_deref().unwrap_or("1"),
                Ctx::PERSON,
                Kind::Num,
            );
            let def = RoleDef {
                fit: fit.unwrap_or(Program {
                    ops: Vec::new(),
                    kind: Kind::Num,
                }),
                label: r
                    .label
                    .unwrap_or_else(|| format!("text.role.{}", local_part(&full))),
                id: full.clone(),
                wage: r.wage.clamp(0, 1_000_000),
                min_age: r
                    .min_age
                    .as_deref()
                    .map_or(0, |a| dur(dpy, a, &file, "min_age", cx.errors)),
                slots: r.slots.unwrap_or(0),
                hereditary: r.hereditary.unwrap_or(false),
            };
            insert_def(
                &mut role_defs,
                full,
                pack,
                def,
                ov(r.override_),
                &file,
                cx.errors,
            );
        }
    }
    let roles: Vec<RoleDef> = role_defs.into_values().map(|(_, d)| d).collect();
    let role_names: BTreeSet<String> = roles.iter().map(|r| local_part(&r.id).to_owned()).collect();

    // Storylet ids first, so spawn_storylet can be checked while compiling.
    let mut storylet_names: BTreeSet<String> = BTreeSet::new();
    for pack in order {
        if let Some(files) = sources.get(pack) {
            for (path, text) in files.iter().filter(|(p, _)| p.starts_with("storylets/")) {
                let file = format!("{pack}:{path}");
                let mut scratch = Vec::new();
                if let Some(raw) = parse_toml::<RawStorylets>(&file, text, &mut scratch) {
                    storylet_names.extend(
                        raw.storylet
                            .iter()
                            .map(|s| s.id.rsplit(':').next().unwrap_or("").to_owned()),
                    );
                }
            }
        }
    }

    // ---- actions (goals need their indices) ----
    let mut raw_actions: BTreeMap<String, (String, String, RawAction)> = BTreeMap::new();
    for pack in order {
        let Some(text) = sources.get(pack).and_then(|f| f.get("actions.toml")) else {
            continue;
        };
        let file = format!("{pack}:actions.toml");
        let Some(raw) = parse_toml::<RawActions>(&file, text, cx.errors) else {
            continue;
        };
        for a in raw.action {
            let Some(full) = qualify(pack, &a.id, &file, cx.errors) else {
                continue;
            };
            let over = ov(a.override_);
            match (raw_actions.contains_key(&full), over) {
                (false, false) | (true, true) => {
                    raw_actions.insert(full, (pack.clone(), file.clone(), a));
                }
                (true, false) => cx.errors.push(ContentError::new(
                    &file,
                    format!(
                        "duplicate id \"{full}\"; add `override = true` to replace it deliberately"
                    ),
                )),
                (false, true) => cx.errors.push(ContentError::new(
                    &file,
                    format!("`override = true` on \"{full}\", which no earlier pack defines"),
                )),
            }
        }
    }
    let action_ids: Vec<String> = raw_actions.keys().cloned().collect();
    let action_index: BTreeMap<String, usize> = action_ids
        .iter()
        .enumerate()
        .map(|(i, id)| (local_part(id).to_owned(), i))
        .collect();

    // Names used to validate symbol arguments.
    let goal_names: BTreeSet<String> = {
        let mut v = BTreeSet::new();
        for pack in order {
            if let Some(text) = sources.get(pack).and_then(|f| f.get("goals.toml")) {
                let mut scratch = Vec::new();
                if let Some(raw) =
                    parse_toml::<RawGoals>(&format!("{pack}:goals.toml"), text, &mut scratch)
                {
                    v.extend(
                        raw.goal
                            .iter()
                            .map(|g| g.id.rsplit(':').next().unwrap_or("").to_owned()),
                    );
                }
            }
        }
        v
    };
    let names = Names {
        needs: need_index.keys().cloned().collect(),
        roles: role_names,
        places: places.iter().map(|p| local_part(p).to_owned()).collect(),
        goals: goal_names,
        traits: trait_ids.iter().map(|t| local_part(t).to_owned()).collect(),
        storylets: storylet_names,
    };
    let mut causes: BTreeSet<String> = BTreeSet::new();

    let mut actions = Vec::new();
    for (full, (_pack, file, a)) in raw_actions {
        cx.file.clone_from(&file);
        let what = format!("action \"{full}\"");
        let behavior = match a.behavior.as_deref().unwrap_or("none") {
            "none" => Behavior::None,
            "work" => Behavior::Work,
            "court" => Behavior::Court,
            "socialize" => Behavior::Socialize,
            "travel" => Behavior::Travel,
            "care" => Behavior::Care,
            other => {
                cx.err(
                    &what,
                    format!(
                        "unknown behavior \"{other}\" (none, work, court, socialize, travel, care)"
                    ),
                );
                Behavior::None
            }
        };
        let targeted = match a.target.as_deref().unwrap_or("none") {
            "none" => false,
            "person" => true,
            other => {
                cx.err(
                    &what,
                    format!("target must be \"none\" or \"person\", got \"{other}\""),
                );
                false
            }
        };
        if matches!(behavior, Behavior::Court | Behavior::Socialize) && !targeted {
            cx.err(&what, "court and socialize need `target = \"person\"`");
        }
        let ctx = if targeted { Ctx::ACTION } else { Ctx::PERSON };
        let requires = a
            .requires
            .as_deref()
            .and_then(|r| cx.expr(&format!("{what} requires"), r, ctx, Kind::Bool));
        let mut considerations = Vec::new();
        for (i, c) in a.consideration.into_iter().enumerate() {
            let cw = format!("{what} consideration {}", i + 1);
            let Some(input) = cx.expr(&cw, &c.input, ctx, Kind::Num) else {
                continue;
            };
            let label = c.label.unwrap_or_else(|| c.input.clone());
            let cv = curve(c.curve, &mut cx, &cw);
            considerations.push(Consideration {
                label,
                input,
                curve: cv,
                weight: positive(c.weight.unwrap_or(1.0), &file, &cw, cx.errors),
            });
        }
        let mut need_effects = Vec::new();
        for (n, v) in a.need_effects.unwrap_or_default() {
            match need_index.get(local_part(&n)) {
                Some(i) => need_effects.push((*i, v.round().clamp(-1000.0, 1000.0) as i32)),
                None => cx.err(&what, format!("need_effects names unknown need \"{n}\"")),
            }
        }
        let effects = cx.effects(
            &format!("{what} effects"),
            &a.effects.unwrap_or_default(),
            ctx,
        );
        for p in effects
            .iter()
            .chain(requires.iter())
            .chain(considerations.iter().map(|c| &c.input))
        {
            scan(p, &mut cx, &names, &mut causes, &what);
        }
        let tags = a
            .tags
            .unwrap_or_default()
            .iter()
            .map(|t| cx.syms.intern(t))
            .collect();
        let duration = dur(
            dpy,
            &a.duration,
            &file,
            &format!("{what} duration"),
            cx.errors,
        );
        if duration == 0 {
            cx.err(&what, "duration must be positive");
        }
        actions.push(ActionDef {
            label: a
                .label
                .unwrap_or_else(|| format!("text.action.{}", local_part(&full))),
            id: full,
            duration,
            requires,
            behavior,
            targeted,
            considerations,
            need_effects,
            effects,
            tags,
            weight: positive(a.weight.unwrap_or(1.0), &file, &what, cx.errors),
            interruptible: a.interruptible.unwrap_or(true),
        });
    }

    // ---- goals ----
    let mut goal_defs: BTreeMap<String, (String, GoalDef)> = BTreeMap::new();
    for pack in order {
        let Some(text) = sources.get(pack).and_then(|f| f.get("goals.toml")) else {
            continue;
        };
        let file = format!("{pack}:goals.toml");
        cx.file.clone_from(&file);
        let Some(raw) = parse_toml::<RawGoals>(&file, text, cx.errors) else {
            continue;
        };
        for g in raw.goal {
            let Some(full) = qualify(pack, &g.id, &file, cx.errors) else {
                continue;
            };
            let what = format!("goal \"{full}\"");
            let (Some(desirability), Some(satisfied)) = (
                cx.expr(
                    &format!("{what} desirability"),
                    &g.desirability,
                    Ctx::PERSON,
                    Kind::Num,
                ),
                cx.expr(
                    &format!("{what} satisfied"),
                    &g.satisfied,
                    Ctx::PERSON,
                    Kind::Bool,
                ),
            ) else {
                continue;
            };
            let mut methods = Vec::new();
            for m in g.method {
                let Some(when) =
                    cx.expr(&format!("{what} method"), &m.when, Ctx::PERSON, Kind::Bool)
                else {
                    continue;
                };
                let mut idx = Vec::new();
                for a in &m.actions {
                    match action_index.get(local_part(a)) {
                        Some(i) => idx.push(*i),
                        None => cx.err(&what, format!("method names unknown action \"{a}\"")),
                    }
                }
                methods.push(GoalMethod { when, actions: idx });
            }
            for p in [&desirability, &satisfied]
                .into_iter()
                .chain(methods.iter().map(|m| &m.when))
            {
                scan(p, &mut cx, &names, &mut causes, &what);
            }
            let def = GoalDef {
                label: g
                    .label
                    .unwrap_or_else(|| format!("text.goal.{}", local_part(&full))),
                id: full.clone(),
                min_age: g
                    .min_age
                    .as_deref()
                    .map_or(0, |a| dur(dpy, a, &file, "min_age", cx.errors)),
                desirability,
                satisfied,
                methods,
            };
            insert_def(
                &mut goal_defs,
                full,
                pack,
                def,
                ov(g.override_),
                &file,
                cx.errors,
            );
        }
    }
    let goals: Vec<GoalDef> = goal_defs.into_values().map(|(_, d)| d).collect();

    // ---- storylets ----
    let mut story_defs: BTreeMap<String, (String, StoryletDef)> = BTreeMap::new();
    for pack in order {
        let Some(files) = sources.get(pack) else {
            continue;
        };
        for (path, text) in files.iter().filter(|(p, _)| p.starts_with("storylets/")) {
            let file = format!("{pack}:{path}");
            cx.file.clone_from(&file);
            let Some(raw) = parse_toml::<RawStorylets>(&file, text, cx.errors) else {
                continue;
            };
            for s in raw.storylet {
                let Some(full) = qualify(pack, &s.id, &file, cx.errors) else {
                    continue;
                };
                let what = format!("storylet \"{full}\"");
                let scope = match s.scope.as_str() {
                    "world" => Scope::World,
                    "settlement" => Scope::Settlement,
                    "household" => Scope::Household,
                    "person" => Scope::Person,
                    "pair" => Scope::Pair,
                    other => {
                        cx.err(&what, format!("unknown scope \"{other}\""));
                        continue;
                    }
                };
                let trigger = match s.trigger.as_str() {
                    "periodic" => Trigger::Periodic,
                    "on_event" => Trigger::OnEvent,
                    "director" => Trigger::Director,
                    "scheduled" => Trigger::Scheduled,
                    other => {
                        cx.err(&what, format!("unknown trigger \"{other}\""));
                        continue;
                    }
                };
                let on = match s.on.as_deref() {
                    None => None,
                    Some("Born") => Some(EventTrigger::Born),
                    Some("Died") => Some(EventTrigger::Died),
                    Some("ComingOfAge") => Some(EventTrigger::ComingOfAge),
                    Some("Partnered") => Some(EventTrigger::Partnered),
                    Some("RelationshipChanged") => Some(EventTrigger::RelationshipChanged),
                    Some(o) => {
                        cx.err(&what, format!("unknown event \"{o}\""));
                        None
                    }
                };
                if trigger == Trigger::OnEvent && on.is_none() {
                    cx.err(&what, "an on_event storylet needs `on = \"...\"`");
                }
                if trigger == Trigger::Periodic && s.period.is_none() {
                    cx.err(&what, "a periodic storylet needs `period`");
                }
                // Role roots: person scopes see `a`; pair scopes see `a` and `b`; others see place/world.
                let ctx = Ctx::STORYLET;
                let requires = s
                    .requires
                    .as_deref()
                    .and_then(|r| cx.expr(&format!("{what} requires"), r, ctx, Kind::Bool));
                let weight = s
                    .weight
                    .as_deref()
                    .and_then(|r| cx.expr(&format!("{what} weight"), r, ctx, Kind::Num));
                let effects = cx.effects(&format!("{what} effects"), &s.effects, ctx);
                let mut choices = Vec::new();
                for c in s.choices {
                    let cw = format!("{what} choice \"{}\"", c.id);
                    let Some(utility) = cx.expr(&cw, &c.utility, ctx, Kind::Num) else {
                        continue;
                    };
                    let ce = cx.effects(&cw, &c.effects, ctx);
                    choices.push(ChoiceDef {
                        label: c.label.unwrap_or_else(|| {
                            format!("text.choice.{}.{}", local_part(&full), c.id)
                        }),
                        id: c.id,
                        utility,
                        effects: ce,
                    });
                }
                for p in effects
                    .iter()
                    .chain(requires.iter())
                    .chain(weight.iter())
                    .chain(
                        choices
                            .iter()
                            .flat_map(|c| c.effects.iter().chain(std::iter::once(&c.utility))),
                    )
                {
                    scan(p, &mut cx, &names, &mut causes, &what);
                }
                let tags = s.tags.iter().map(|t| cx.syms.intern(t)).collect();
                let def = StoryletDef {
                    id: full.clone(),
                    scope,
                    trigger,
                    period: s.period.as_deref().map_or(0, |p| {
                        dur(dpy, p, &file, &format!("{what} period"), cx.errors)
                    }),
                    months: s.months.unwrap_or_default(),
                    on,
                    requires,
                    weight,
                    cooldown: s.cooldown.as_deref().map_or(0, |p| {
                        dur(dpy, p, &file, &format!("{what} cooldown"), cx.errors)
                    }),
                    tension: s.tension.unwrap_or(0).clamp(-100, 100),
                    effects,
                    chronicle: s.chronicle.map(|c| {
                        (
                            c.importance.min(100),
                            c.text
                                .unwrap_or_else(|| format!("text.chronicle.{}", local_part(&full))),
                        )
                    }),
                    choices,
                    tags,
                    pause_for_player: s.pause_for_player.unwrap_or(true),
                };
                insert_def(
                    &mut story_defs,
                    full,
                    pack,
                    def,
                    ov(s.override_),
                    &file,
                    cx.errors,
                );
            }
        }
    }
    let storylets: Vec<StoryletDef> = story_defs.into_values().map(|(_, d)| d).collect();

    // ---- director ----
    let mut director: Option<DirectorDef> = None;
    for pack in order {
        let Some(text) = sources.get(pack).and_then(|f| f.get("director.toml")) else {
            continue;
        };
        let file = format!("{pack}:director.toml");
        cx.file.clone_from(&file);
        let Some(raw) = parse_toml::<RawDirectorFile>(&file, text, cx.errors) else {
            continue;
        };
        let d = raw.director;
        let mut checks = Vec::new();
        for c in d.stagnation_checks {
            let metric = match c.metric.as_str() {
                "population_growth_10y" => Metric::PopulationGrowth10y,
                "gini_wealth" => Metric::GiniWealth,
                "notable_events_last_5y" => Metric::NotableEvents5y,
                other => {
                    cx.err("director", format!("unknown metric \"{other}\" (population_growth_10y, gini_wealth, notable_events_last_5y)"));
                    continue;
                }
            };
            checks.push(StagnationCheck {
                metric,
                below: c.below,
                above: c.above,
                inject_tags: c.inject_tags.iter().map(|t| cx.syms.intern(t)).collect(),
            });
        }
        director = Some(DirectorDef {
            tick: dur(dpy, &d.tick, &file, "director tick", cx.errors).max(1),
            base: d.base,
            wave_period: dur(dpy, &d.wave_period, &file, "wave_period", cx.errors).max(1),
            wave_amplitude: d.wave_amplitude,
            decay: positive(d.decay, &file, "decay", cx.errors),
            checks,
        });
    }

    // ---- economy ----
    let mut economy: Option<EconomyDef> = None;
    for pack in order {
        let Some(text) = sources.get(pack).and_then(|f| f.get("economy.toml")) else {
            continue;
        };
        let file = format!("{pack}:economy.toml");
        let Some(raw) = parse_toml::<RawEconomyFile>(&file, text, cx.errors) else {
            continue;
        };
        let f = raw.food;
        let modifiers: Vec<ModifierDef> = raw
            .modifier
            .into_iter()
            .map(|(k, m)| ModifierDef {
                sym: cx.syms.intern(&k),
                harvest: m.harvest.unwrap_or(1.0).clamp(0.0, 4.0),
                prosperity: m.prosperity.unwrap_or(0).clamp(-100, 100),
            })
            .collect();
        if f.harvest_curve.is_empty()
            || f.harvest_curve.len() > 64
            || f.ration_per_person_month < 0
            || f.base_price <= 0
            || f.price_min <= 0
            || f.price_max < f.price_min
        {
            cx.errors.push(ContentError::new(&file, "food: need a harvest_curve (1..64 entries), ration >= 0, base_price > 0 and 0 < price_min <= price_max"));
            continue;
        }
        economy = Some(EconomyDef {
            ration: f.ration_per_person_month,
            base_price: f.base_price,
            price_k: positive(f.price_k, &file, "price_k", cx.errors),
            price_min: f.price_min,
            price_max: f.price_max,
            harvest_per_capita: f.harvest_per_capita_year.max(0),
            harvest_curve: f.harvest_curve,
            stock_cap_months: f.stock_cap_months.max(1),
            modifiers,
        });
    }

    let missing = |what: &str, cx: &mut Cx<'_>| {
        cx.errors
            .push(ContentError::new("", format!("no pack provides {what}")))
    };
    let director = director.unwrap_or_else(|| {
        missing("director.toml", &mut cx);
        DirectorDef {
            tick: 1,
            base: 0.0,
            wave_period: 1,
            wave_amplitude: 0.0,
            decay: 0.0,
            checks: Vec::new(),
        }
    });
    let economy = economy.unwrap_or_else(|| {
        missing("economy.toml", &mut cx);
        EconomyDef {
            ration: 0,
            base_price: 1,
            price_k: 0.0,
            price_min: 1,
            price_max: 1,
            harvest_per_capita: 0,
            harvest_curve: vec![1.0],
            stock_cap_months: 1,
            modifiers: Vec::new(),
        }
    });
    if needs.is_empty() {
        missing("needs.toml", &mut cx);
    }
    if actions.is_empty() {
        missing("actions.toml", &mut cx);
    }
    let blank = || Program {
        ops: Vec::new(),
        kind: Kind::Num,
    };
    let attraction = attraction_src.and_then(|(file, src)| {
        cx.file = file;
        cx.expr("courtship attraction", &src, Ctx::ACTION, Kind::Num)
    });
    let desire = desire_src.and_then(|(file, src)| {
        cx.file = file;
        cx.expr("fertility desire", &src, Ctx::PERSON, Kind::Num)
    });
    for p in attraction.iter().chain(desire.iter()) {
        scan(p, &mut cx, &names, &mut causes, "lifecycle");
    }
    // Every storylet with a chronicle line, choice or action label is checked by the text pass.
    Extras {
        needs,
        actions,
        roles,
        goals,
        storylets,
        director,
        economy,
        symbols: cx.syms,
        causes: causes.into_iter().collect(),
        attraction: attraction.unwrap_or_else(blank),
        desire: desire.unwrap_or_else(blank),
    }
}
