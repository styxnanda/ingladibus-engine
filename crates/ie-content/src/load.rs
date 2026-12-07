//! Pack loading pipeline: collect files, resolve dependencies, parse, merge, validate.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use ie_types::{Calendar, NameId, parse_duration};
use serde::de::DeserializeOwned;

use crate::db::{
    ContentDb, CourtshipDef, Expression, FertilityDef, GeneDef, GeneInit, GeneticsDef, LocationDef,
    MortalityDef, NameTable, PackInfo, Residence, SetupDef, StageDef, TraitDef,
};
use crate::error::{ContentError, ContentErrors};
use crate::raw::{
    RawCalendar, RawCourtship, RawFertility, RawGenes, RawLifecycle, RawLocations, RawMortality,
    RawNames, RawPack, RawSetup, RawText,
};

/// Largest accepted pack file, in bytes.
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Largest total size of all files of one load.
const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;
/// Most packs in one dependency chain.
const MAX_PACKS: usize = 16;
/// Most names files per pack.
const MAX_NAME_FILES: usize = 64;
/// Sanity caps so a hostile pack cannot ask for absurd worlds.
const MAX_FOUNDERS: u32 = 5_000;
const MAX_ITEMS: usize = 10_000;

/// A trait definition plus its unresolved gene references.
type TraitEntry = (TraitDef, Vec<(String, f64)>);

/// Normalized text of the files of one pack, keyed by pack-relative path (`/` separators).
type Files = BTreeMap<String, String>;

/// Strip a UTF-8 BOM and turn CRLF into LF, so hashes match across platforms (docs/16 §3).
fn normalize(text: &str) -> String {
    text.strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n")
}

pub(crate) fn parse_toml<T: DeserializeOwned>(
    file: &str,
    text: &str,
    errors: &mut Vec<ContentError>,
) -> Option<T> {
    match toml::from_str::<T>(text) {
        Ok(v) => Some(v),
        Err(e) => {
            let (line, column) = e.span().map_or((None, None), |span| {
                let before = &text[..span.start.min(text.len())];
                let line = before.matches('\n').count() + 1;
                let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
                (u32::try_from(line).ok(), u32::try_from(col).ok())
            });
            errors.push(ContentError {
                file: file.to_owned(),
                line,
                column,
                message: e.message().to_owned(),
            });
            None
        }
    }
}

/// Read the files of one pack directory.
fn collect_dir(dir: &Path, total: &mut u64) -> Result<Files, ContentError> {
    let label = dir.display().to_string();
    let read = |rel: &str, total: &mut u64| -> Result<Option<String>, ContentError> {
        let path = dir.join(rel);
        let Ok(meta) = fs::metadata(&path) else {
            return Ok(None);
        };
        if !meta.is_file() {
            return Ok(None);
        }
        if meta.len() > MAX_FILE_BYTES {
            return Err(ContentError::new(
                format!("{label}/{rel}"),
                format!("file is larger than {MAX_FILE_BYTES} bytes"),
            ));
        }
        *total += meta.len();
        if *total > MAX_TOTAL_BYTES {
            return Err(ContentError::new(
                label.clone(),
                "pack files are too large in total",
            ));
        }
        let bytes = fs::read(&path).map_err(|e| {
            ContentError::new(format!("{label}/{rel}"), format!("cannot read file: {e}"))
        })?;
        let text = String::from_utf8(bytes)
            .map_err(|_| ContentError::new(format!("{label}/{rel}"), "file is not valid UTF-8"))?;
        Ok(Some(normalize(&text)))
    };
    let mut files = Files::new();
    let manifest = read("pack.toml", total)?
        .ok_or_else(|| ContentError::new(label.clone(), "no pack.toml found"))?;
    files.insert("pack.toml".to_owned(), manifest);
    for rel in [
        "calendar.toml",
        "lifecycle.toml",
        "genes.toml",
        "locations.toml",
        "text/en.toml",
        "text/id.toml",
        "needs.toml",
        "actions.toml",
        "roles.toml",
        "goals.toml",
        "economy.toml",
        "director.toml",
    ] {
        if let Some(t) = read(rel, total)? {
            files.insert(rel.to_owned(), t);
        }
    }
    // Setup file is named by the manifest; read it if present and a plain relative name.
    if let Some(Ok(m)) = files.get("pack.toml").map(|t| toml::from_str::<RawPack>(t))
        && let Some(setup) = m.seed_setup
        && !setup.contains(['/', '\\'])
        && !setup.starts_with('.')
        && let Some(t) = read(&setup, total)?
    {
        files.insert(setup, t);
    }
    // names/*.toml, sorted by name for determinism.
    if let Ok(rd) = fs::read_dir(dir.join("names")) {
        let mut names: Vec<String> = rd
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".toml"))
            .collect();
        names.sort();
        names.truncate(MAX_NAME_FILES);
        for n in names {
            let rel = format!("names/{n}");
            if let Some(t) = read(&rel, total)? {
                files.insert(rel, t);
            }
        }
    }
    // storylets/*.toml
    if let Ok(rd) = fs::read_dir(dir.join("storylets")) {
        let mut names: Vec<String> = rd
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".toml"))
            .collect();
        names.sort();
        names.truncate(MAX_NAME_FILES);
        for n in names {
            let rel = format!("storylets/{n}");
            if let Some(t) = read(&rel, total)? {
                files.insert(rel, t);
            }
        }
    }
    Ok(files)
}

/// Load a pack and everything it depends on. Dependencies are looked up as sibling
/// directories of `dir` named after the dependency id.
pub fn load_pack(dir: &Path) -> Result<ContentDb, ContentErrors> {
    let mut total = 0u64;
    let root_files = collect_dir(dir, &mut total).map_err(|e| ContentErrors(vec![e]))?;
    let root_manifest = manifest_of("root", &root_files).map_err(|e| ContentErrors(vec![e]))?;
    let root_id = root_manifest.id.clone();
    let parent = dir.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut fetch = |id: &str| -> Result<Files, ContentError> {
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        {
            return Err(ContentError::new(id, "invalid pack id in depends"));
        }
        collect_dir(&parent.join(id), &mut total)
    };
    let mut sources = BTreeMap::new();
    sources.insert(root_id.clone(), root_files);
    gather(&root_id, &mut sources, &mut fetch).map_err(|e| ContentErrors(vec![e]))?;
    build(&root_id, sources)
}

/// Load from in-memory sources: pack id -> (relative path -> file text). For tests and fuzzing.
pub fn load_pack_from_sources(
    root: &str,
    sources: BTreeMap<String, BTreeMap<String, String>>,
) -> Result<ContentDb, ContentErrors> {
    let mut sources: BTreeMap<String, Files> = sources
        .into_iter()
        .map(|(id, files)| {
            (
                id,
                files.into_iter().map(|(p, t)| (p, normalize(&t))).collect(),
            )
        })
        .collect();
    let mut errors = Vec::new();
    for (id, files) in &sources {
        for (path, text) in files {
            if text.len() as u64 > MAX_FILE_BYTES {
                errors.push(ContentError::new(
                    format!("{id}:{path}"),
                    "file is too large",
                ));
            }
        }
    }
    if !errors.is_empty() {
        return Err(ContentErrors(errors));
    }
    let known = sources.clone();
    let mut fetch = |id: &str| {
        known
            .get(id)
            .cloned()
            .ok_or_else(|| ContentError::new(id, "dependency not found"))
    };
    gather(root, &mut sources, &mut fetch).map_err(|e| ContentErrors(vec![e]))?;
    build(root, sources)
}

fn manifest_of(label: &str, files: &Files) -> Result<RawPack, ContentError> {
    let text = files
        .get("pack.toml")
        .ok_or_else(|| ContentError::new(label, "no pack.toml"))?;
    let mut errs = Vec::new();
    parse_toml::<RawPack>(&format!("{label}:pack.toml"), text, &mut errs).ok_or_else(|| {
        errs.into_iter()
            .next()
            .unwrap_or_else(|| ContentError::new(label, "bad pack.toml"))
    })
}

/// Fetch every transitive dependency of `id` into `sources`.
fn gather(
    id: &str,
    sources: &mut BTreeMap<String, Files>,
    fetch: &mut dyn FnMut(&str) -> Result<Files, ContentError>,
) -> Result<(), ContentError> {
    let mut stack = vec![id.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(cur) = stack.pop() {
        if !seen.insert(cur.clone()) {
            continue;
        }
        if seen.len() > MAX_PACKS {
            return Err(ContentError::new(
                &cur,
                "too many packs in the dependency chain",
            ));
        }
        if !sources.contains_key(&cur) {
            let files = fetch(&cur)?;
            sources.insert(cur.clone(), files);
        }
        let files = sources
            .get(&cur)
            .ok_or_else(|| ContentError::new(&cur, "pack vanished"))?;
        let m = manifest_of(&cur, files)?;
        if m.id != cur {
            return Err(ContentError::new(
                format!("{cur}:pack.toml"),
                format!(
                    "manifest id \"{}\" does not match its directory \"{cur}\"",
                    m.id
                ),
            ));
        }
        stack.extend(m.depends);
    }
    Ok(())
}

/// Dependency order: a pack comes after its dependencies; ties by `load_order`, then id.
fn order_packs(
    root: &str,
    manifests: &BTreeMap<String, RawPack>,
) -> Result<Vec<String>, ContentError> {
    // Only packs reachable from the root take part.
    let mut reach = BTreeSet::new();
    let mut stack = vec![root.to_owned()];
    while let Some(id) = stack.pop() {
        if reach.insert(id.clone())
            && let Some(m) = manifests.get(&id)
        {
            stack.extend(m.depends.iter().cloned());
        }
    }
    let mut placed: Vec<String> = Vec::new();
    while placed.len() < reach.len() {
        let next = reach
            .iter()
            .filter(|id| !placed.contains(id))
            .filter(|id| {
                manifests
                    .get(*id)
                    .is_some_and(|m| m.depends.iter().all(|d| placed.contains(d)))
            })
            .min_by_key(|id| {
                (
                    manifests.get(*id).map_or(0, |m| m.load_order),
                    (*id).clone(),
                )
            })
            .cloned();
        match next {
            Some(id) => placed.push(id),
            None => return Err(ContentError::new(root, "dependency cycle between packs")),
        }
    }
    Ok(placed)
}

/// `pack:local` stays as is; a bare `local` gets the pack prefix. Ids are ASCII `[a-z0-9_]`.
pub(crate) fn qualify(
    pack: &str,
    id: &str,
    file: &str,
    errors: &mut Vec<ContentError>,
) -> Option<String> {
    let ok_part = |p: &str| {
        !p.is_empty()
            && p.len() <= 64
            && p.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    let full = if let Some((ns, local)) = id.split_once(':') {
        if ok_part(ns) && ok_part(local) {
            Some(id.to_owned())
        } else {
            None
        }
    } else if ok_part(id) {
        Some(format!("{pack}:{id}"))
    } else {
        None
    };
    if full.is_none() {
        errors.push(ContentError::new(file, format!("invalid id \"{id}\": use lowercase ASCII letters, digits and underscores, optionally as pack:id")));
    }
    full
}

pub(crate) fn local_part(full: &str) -> &str {
    full.split_once(':').map_or(full, |(_, l)| l)
}

/// Insert a definition, enforcing the no-silent-duplicates rule (docs/08 §1 step 3).
pub(crate) fn insert_def<T>(
    map: &mut BTreeMap<String, (String, T)>,
    id: String,
    pack: &str,
    value: T,
    over: bool,
    file: &str,
    errors: &mut Vec<ContentError>,
) {
    match (map.contains_key(&id), over) {
        (false, false) => {
            map.insert(id, (pack.to_owned(), value));
        }
        (true, true) => {
            map.insert(id, (pack.to_owned(), value));
        }
        (true, false) => {
            let first = map.get(&id).map_or("?", |(p, _)| p.as_str()).to_owned();
            errors.push(ContentError::new(file, format!("duplicate id \"{id}\" (first defined in pack \"{first}\"); add `override = true` to replace it deliberately")));
        }
        (false, true) => errors.push(ContentError::new(
            file,
            format!("`override = true` on \"{id}\", which no earlier pack defines"),
        )),
    }
}

pub(crate) fn duration(
    cal_days: u32,
    s: &str,
    file: &str,
    what: &str,
    errors: &mut Vec<ContentError>,
) -> u64 {
    match parse_duration(s, cal_days) {
        Ok(v) => v,
        Err(e) => {
            errors.push(ContentError::new(
                file,
                format!("{what}: bad duration \"{s}\": {e}"),
            ));
            0
        }
    }
}

pub(crate) fn prob(v: f64, file: &str, what: &str, errors: &mut Vec<ContentError>) -> f64 {
    if !(0.0..=1.0).contains(&v) || v.is_nan() {
        errors.push(ContentError::new(
            file,
            format!("{what} must be between 0 and 1, got {v}"),
        ));
        return 0.0;
    }
    v
}

pub(crate) fn positive(v: f64, file: &str, what: &str, errors: &mut Vec<ContentError>) -> f64 {
    if v.is_nan() || v < 0.0 || !v.is_finite() {
        errors.push(ContentError::new(
            file,
            format!("{what} must be a finite number >= 0, got {v}"),
        ));
        return 0.0;
    }
    v
}

/// The merge-and-validate stage. Pure: no IO.
#[allow(clippy::too_many_lines)]
fn build(root: &str, sources: BTreeMap<String, Files>) -> Result<ContentDb, ContentErrors> {
    let mut errors: Vec<ContentError> = Vec::new();

    // 1. Manifests and order.
    let mut manifests: BTreeMap<String, RawPack> = BTreeMap::new();
    for (id, files) in &sources {
        match manifest_of(id, files) {
            Ok(m) => {
                manifests.insert(id.clone(), m);
            }
            Err(e) => errors.push(e),
        }
    }
    if !errors.is_empty() {
        return Err(ContentErrors(errors));
    }
    let order = order_packs(root, &manifests).map_err(|e| ContentErrors(vec![e]))?;
    let engine = semver::Version::parse(env!("CARGO_PKG_VERSION")).ok();
    let mut packs = Vec::new();
    for id in &order {
        let Some(m) = manifests.get(id) else { continue };
        if let (Some(req), Some(ver)) = (&m.engine, &engine) {
            match semver::VersionReq::parse(req) {
                Ok(r) if r.matches(ver) => {}
                Ok(_) => errors.push(ContentError::new(
                    format!("{id}:pack.toml"),
                    format!("pack needs engine \"{req}\" but this engine is {ver}"),
                )),
                Err(e) => errors.push(ContentError::new(
                    format!("{id}:pack.toml"),
                    format!("bad engine requirement: {e}"),
                )),
            }
        }
        packs.push(PackInfo {
            id: id.clone(),
            version: m.version.clone(),
        });
    }

    // 2. Content hash over normalized files in load order.
    let mut hasher = blake3::Hasher::new();
    for id in &order {
        hasher.update(id.as_bytes());
        hasher.update(&[0]);
        if let Some(files) = sources.get(id) {
            for (path, text) in files {
                hasher.update(path.as_bytes());
                hasher.update(&[0]);
                hasher.update(&(text.len() as u64).to_le_bytes());
                hasher.update(text.as_bytes());
            }
        }
    }
    let content_hash = *hasher.finalize().as_bytes();

    // 3. Calendar: the last pack that provides one.
    let mut calendar: Option<Calendar> = None;
    for id in &order {
        let Some(text) = sources.get(id).and_then(|f| f.get("calendar.toml")) else {
            continue;
        };
        let file = format!("{id}:calendar.toml");
        if let Some(raw) = parse_toml::<RawCalendar>(&file, text, &mut errors) {
            match Calendar::new(raw.months) {
                Some(c) if c.days_per_year() <= 10_000 => calendar = Some(c),
                _ => errors.push(ContentError::new(&file, "months must be a non-empty list of positive day counts (at most 10000 days a year)")),
            }
        }
    }
    let Some(calendar) = calendar else {
        errors.push(ContentError::new("", "no pack provides calendar.toml"));
        return Err(ContentErrors(errors));
    };
    let dpy = calendar.days_per_year().max(1);

    // 4. Lifecycle (stages are id'd defs; the rest are singletons, last pack wins).
    let mut stage_defs: BTreeMap<String, (String, StageDef)> = BTreeMap::new();
    let mut mort_raw: Option<(String, RawMortality)> = None;
    let mut fert_raw: Option<(String, RawFertility)> = None;
    let mut court_raw: Option<(String, RawCourtship)> = None;
    for id in &order {
        let Some(text) = sources.get(id).and_then(|f| f.get("lifecycle.toml")) else {
            continue;
        };
        let file = format!("{id}:lifecycle.toml");
        let Some(raw) = parse_toml::<RawLifecycle>(&file, text, &mut errors) else {
            continue;
        };
        for s in raw.stage {
            let Some(full) = qualify(id, &s.id, &file, &mut errors) else {
                continue;
            };
            let from_age = duration(dpy, &s.from_age, &file, "stage from_age", &mut errors);
            let def = StageDef {
                label: s
                    .label
                    .unwrap_or_else(|| format!("text.stage.{}", local_part(&full))),
                id: full.clone(),
                from_age,
                can_court: s.can_court.unwrap_or(false),
                can_work: s.can_work.unwrap_or(false),
                coming_of_age: s.coming_of_age.unwrap_or(false),
            };
            insert_def(
                &mut stage_defs,
                full,
                id,
                def,
                s.override_.unwrap_or(false),
                &file,
                &mut errors,
            );
        }
        if let Some(m) = raw.mortality {
            mort_raw = Some((file.clone(), m));
        }
        if let Some(f) = raw.fertility {
            fert_raw = Some((file.clone(), f));
        }
        if let Some(c) = raw.courtship {
            court_raw = Some((file, c));
        }
    }
    let mut stages: Vec<StageDef> = stage_defs.into_values().map(|(_, d)| d).collect();
    stages.sort_by(|a, b| (a.from_age, &a.id).cmp(&(b.from_age, &b.id)));
    if stages.is_empty() {
        errors.push(ContentError::new(
            "",
            "no life stages defined (lifecycle.toml)",
        ));
    } else {
        if stages[0].from_age != 0 {
            errors.push(ContentError::new(
                "",
                format!(
                    "the first life stage \"{}\" must start at age 0",
                    stages[0].id
                ),
            ));
        }
        for w in stages.windows(2) {
            if w[0].from_age == w[1].from_age {
                errors.push(ContentError::new(
                    "",
                    format!(
                        "life stages \"{}\" and \"{}\" start at the same age",
                        w[0].id, w[1].id
                    ),
                ));
            }
        }
        match stages.iter().filter(|s| s.coming_of_age).count() {
            1 => {}
            n => errors.push(ContentError::new(
                "",
                format!("exactly one life stage needs `coming_of_age = true`, found {n}"),
            )),
        }
        if stages.len() > 200 {
            errors.push(ContentError::new("", "too many life stages"));
        }
    }

    let mortality = mort_raw.map(|(file, m)| {
        let infant_until = duration(
            dpy,
            &m.infant_extra.until,
            &file,
            "infant_extra.until",
            &mut errors,
        );
        let max_age = duration(dpy, &m.max_age, &file, "max_age", &mut errors);
        if max_age == 0 {
            errors.push(ContentError::new(&file, "max_age must be positive"));
        }
        MortalityDef {
            a: positive(m.gompertz_a, &file, "gompertz_a", &mut errors),
            b: positive(m.gompertz_b, &file, "gompertz_b", &mut errors),
            c: positive(m.makeham_c, &file, "makeham_c", &mut errors),
            infant_until,
            infant_rate: positive(m.infant_extra.rate, &file, "infant_extra.rate", &mut errors),
            max_age,
            low_health_mult: positive(m.low_health_mult, &file, "low_health_mult", &mut errors),
            frailty_mult: positive(m.frailty_mult, &file, "frailty_mult", &mut errors),
            childbirth_risk: prob(m.childbirth_risk, &file, "childbirth_risk", &mut errors),
        }
    });
    let desire_src = fert_raw
        .as_ref()
        .map(|(file, f)| (file.clone(), f.desire.clone()));
    let attraction_src = court_raw
        .as_ref()
        .map(|(file, c)| (file.clone(), c.attraction.clone()));
    let fertility = fert_raw.map(|(file, f)| {
        let mut curve = Vec::new();
        for (age, p) in &f.curve {
            curve.push((
                duration(dpy, age, &file, "fertility curve age", &mut errors),
                prob(*p, &file, "fertility curve probability", &mut errors),
            ));
        }
        if curve.is_empty() || curve.windows(2).any(|w| w[0].0 >= w[1].0) {
            errors.push(ContentError::new(
                &file,
                "fertility curve needs at least one point, with strictly ascending ages",
            ));
        }
        let check_interval = duration(dpy, &f.check_interval, &file, "check_interval", &mut errors);
        if check_interval == 0 {
            errors.push(ContentError::new(&file, "check_interval must be positive"));
        }
        FertilityDef {
            curve,
            check_interval: check_interval.max(1),
            pregnancy: duration(
                dpy,
                &f.pregnancy_duration,
                &file,
                "pregnancy_duration",
                &mut errors,
            ),
            twins_chance: prob(f.twins_chance, &file, "twins_chance", &mut errors),
            postpartum: duration(dpy, &f.postpartum, &file, "postpartum", &mut errors),
            carrying_capacity: f.carrying_capacity.max(1),
        }
    });
    let courtship = court_raw.map(|(file, c)| {
        let residence = match c.residence.as_str() {
            "patrilocal" => Residence::Patrilocal,
            "matrilocal" => Residence::Matrilocal,
            other => {
                errors.push(ContentError::new(
                    &file,
                    format!("residence must be \"patrilocal\" or \"matrilocal\", got \"{other}\""),
                ));
                Residence::Patrilocal
            }
        };
        if c.kinship_depth == 0 || c.kinship_depth > 12 {
            errors.push(ContentError::new(
                &file,
                "kinship_depth must be between 1 and 12",
            ));
        }
        CourtshipDef {
            min_attraction: c.min_attraction,
            success: prob(c.success, &file, "success", &mut errors),
            taboo_kinship: prob(c.taboo_kinship, &file, "taboo_kinship", &mut errors),
            kinship_depth: c.kinship_depth.clamp(1, 12),
            remarry_delay: duration(dpy, &c.remarry_delay, &file, "remarry_delay", &mut errors),
            residence,
        }
    });

    // 5. Genes and traits.
    let mut gene_defs: BTreeMap<String, (String, GeneDef)> = BTreeMap::new();
    let mut trait_defs: BTreeMap<String, (String, TraitEntry)> = BTreeMap::new();
    let mut genetics: Option<GeneticsDef> = None;
    for id in &order {
        let Some(text) = sources.get(id).and_then(|f| f.get("genes.toml")) else {
            continue;
        };
        let file = format!("{id}:genes.toml");
        let Some(raw) = parse_toml::<RawGenes>(&file, text, &mut errors) else {
            continue;
        };
        if let Some(g) = raw.genetics {
            genetics = Some(GeneticsDef {
                trait_noise_sd: positive(g.trait_noise_sd, &file, "trait_noise_sd", &mut errors),
                inbreeding_frailty_scale: positive(
                    g.inbreeding_frailty_scale,
                    &file,
                    "inbreeding_frailty_scale",
                    &mut errors,
                ),
            });
        }
        for g in raw.gene {
            let Some(full) = qualify(id, &g.id, &file, &mut errors) else {
                continue;
            };
            let init = match g.init.dist.as_str() {
                "normal" => match (g.init.mean, g.init.sd) {
                    (Some(mean), Some(sd)) => GeneInit::Normal {
                        mean,
                        sd: positive(sd, &file, "init.sd", &mut errors),
                    },
                    _ => {
                        errors.push(ContentError::new(
                            &file,
                            format!("gene \"{full}\": normal init needs `mean` and `sd`"),
                        ));
                        GeneInit::Normal {
                            mean: 500.0,
                            sd: 0.0,
                        }
                    }
                },
                "bernoulli" => match (g.init.p, g.init.high, g.init.low) {
                    (Some(p), Some(high), Some(low)) if high <= 1000 && low <= 1000 => {
                        GeneInit::Bernoulli {
                            p: prob(p, &file, "init.p", &mut errors),
                            high,
                            low,
                        }
                    }
                    _ => {
                        errors.push(ContentError::new(&file, format!("gene \"{full}\": bernoulli init needs `p`, `high` and `low` (0..=1000)")));
                        GeneInit::Bernoulli {
                            p: 0.0,
                            high: 0,
                            low: 0,
                        }
                    }
                },
                other => {
                    errors.push(ContentError::new(&file, format!("gene \"{full}\": unknown init dist \"{other}\" (use normal or bernoulli)")));
                    GeneInit::Normal {
                        mean: 500.0,
                        sd: 0.0,
                    }
                }
            };
            let expression = match g.expression.as_str() {
                "additive" => Expression::Additive,
                "dominant_high" => Expression::DominantHigh,
                "dominant_low" => Expression::DominantLow,
                "recessive_threshold" => Expression::RecessiveThreshold,
                other => {
                    errors.push(ContentError::new(
                        &file,
                        format!("gene \"{full}\": unknown expression \"{other}\""),
                    ));
                    Expression::Additive
                }
            };
            if expression == Expression::RecessiveThreshold && g.threshold.is_none_or(|t| t > 1000)
            {
                errors.push(ContentError::new(
                    &file,
                    format!("gene \"{full}\": recessive_threshold needs `threshold` (0..=1000)"),
                ));
            }
            let def = GeneDef {
                label: g
                    .label
                    .unwrap_or_else(|| format!("text.gene.{}", local_part(&full))),
                id: full.clone(),
                init,
                expression,
                threshold: g.threshold.unwrap_or(1000).min(1000),
                mutation_rate: prob(g.mutation.rate, &file, "mutation.rate", &mut errors),
                mutation_sd: positive(g.mutation.sd, &file, "mutation.sd", &mut errors),
            };
            insert_def(
                &mut gene_defs,
                full,
                id,
                def,
                g.override_.unwrap_or(false),
                &file,
                &mut errors,
            );
        }
        for t in raw.trait_mapping {
            let Some(full) = qualify(id, &t.trait_id, &file, &mut errors) else {
                continue;
            };
            if t.genes.is_empty() {
                errors.push(ContentError::new(
                    &file,
                    format!("trait \"{full}\" lists no genes"),
                ));
            }
            let refs: Vec<(String, f64)> = t
                .genes
                .iter()
                .filter_map(|(g, w)| {
                    qualify(id, g, &file, &mut errors)
                        .map(|q| (q, positive(*w, &file, "gene weight", &mut errors)))
                })
                .collect();
            let def = TraitDef {
                label: t
                    .label
                    .unwrap_or_else(|| format!("text.trait.{}", local_part(&full))),
                id: full.clone(),
                genes: Vec::new(),
                heritability: prob(t.heritability, &file, "heritability", &mut errors),
            };
            insert_def(
                &mut trait_defs,
                full,
                id,
                (def, refs),
                t.override_.unwrap_or(false),
                &file,
                &mut errors,
            );
        }
    }
    let genes: Vec<GeneDef> = gene_defs.into_values().map(|(_, g)| g).collect();
    let gene_index: BTreeMap<&str, usize> = genes
        .iter()
        .enumerate()
        .map(|(i, g)| (g.id.as_str(), i))
        .collect();
    let mut traits = Vec::new();
    for (_, ((mut def, refs),)) in trait_defs.into_values().map(|(p, t)| (p, (t,))) {
        for (g, w) in refs {
            match gene_index.get(g.as_str()) {
                Some(i) => def.genes.push((*i, w)),
                None => errors.push(ContentError::new(
                    "genes.toml",
                    format!("trait \"{}\" uses unknown gene \"{g}\"", def.id),
                )),
            }
        }
        if def.genes.iter().map(|(_, w)| *w).sum::<f64>() <= 0.0 {
            errors.push(ContentError::new(
                "genes.toml",
                format!("trait \"{}\" has no positive gene weight", def.id),
            ));
        }
        traits.push(def);
    }
    if genes.len() > 64 || traits.len() > 64 {
        errors.push(ContentError::new(
            "genes.toml",
            "at most 64 genes and 64 traits are supported",
        ));
    }

    // 6. Names, locations, setup, text.
    let mut names = NameTable::default();
    let mut name_index: BTreeMap<String, NameId> = BTreeMap::new();
    for id in &order {
        let Some(files) = sources.get(id) else {
            continue;
        };
        for (path, text) in files.iter().filter(|(p, _)| p.starts_with("names/")) {
            let file = format!("{id}:{path}");
            let Some(raw) = parse_toml::<RawNames>(&file, text, &mut errors) else {
                continue;
            };
            let mut intern = |s: &str, errors: &mut Vec<ContentError>| -> Option<NameId> {
                let s = s.trim();
                if s.is_empty() || s.chars().count() > 40 || s.chars().any(char::is_control) {
                    errors.push(ContentError::new(&file, format!("bad name \"{s}\": names must be 1-40 characters without control characters")));
                    return None;
                }
                if let Some(id) = name_index.get(s) {
                    return Some(*id);
                }
                let nid = NameId(u32::try_from(names.all.len()).unwrap_or(u32::MAX));
                names.all.push(s.to_owned());
                name_index.insert(s.to_owned(), nid);
                Some(nid)
            };
            for n in &raw.given_male {
                if let Some(i) = intern(n, &mut errors) {
                    names.given_male.push(i);
                }
            }
            for n in &raw.given_female {
                if let Some(i) = intern(n, &mut errors) {
                    names.given_female.push(i);
                }
            }
            for n in &raw.family {
                if let Some(i) = intern(n, &mut errors) {
                    names.family.push(i);
                }
            }
        }
    }
    if names.given_male.is_empty() || names.given_female.is_empty() || names.family.is_empty() {
        errors.push(ContentError::new(
            "names",
            "need at least one male given name, one female given name and one family name",
        ));
    }
    if names.all.len() > MAX_ITEMS {
        errors.push(ContentError::new("names", "too many names"));
    }

    let mut loc_defs: BTreeMap<String, (String, LocationDef)> = BTreeMap::new();
    for id in &order {
        let Some(text) = sources.get(id).and_then(|f| f.get("locations.toml")) else {
            continue;
        };
        let file = format!("{id}:locations.toml");
        let Some(raw) = parse_toml::<RawLocations>(&file, text, &mut errors) else {
            continue;
        };
        for l in raw.location {
            let Some(full) = qualify(id, &l.id, &file, &mut errors) else {
                continue;
            };
            let def = LocationDef {
                label: l
                    .label
                    .unwrap_or_else(|| format!("text.location.{}", local_part(&full))),
                id: full.clone(),
            };
            insert_def(
                &mut loc_defs,
                full,
                id,
                def,
                l.override_.unwrap_or(false),
                &file,
                &mut errors,
            );
        }
    }
    let locations: Vec<LocationDef> = loc_defs.into_values().map(|(_, l)| l).collect();
    if locations.is_empty() {
        errors.push(ContentError::new(
            "",
            "no locations defined (locations.toml)",
        ));
    }
    if locations.len() > 255 {
        errors.push(ContentError::new(
            "locations.toml",
            "at most 255 locations are supported",
        ));
    }

    let mut text_map = RawText::new();
    let mut texts: BTreeMap<String, RawText> = BTreeMap::new();
    for id in &order {
        let Some(text) = sources.get(id).and_then(|f| f.get("text/id.toml")) else {
            continue;
        };
        if let Some(t) = parse_toml::<RawText>(&format!("{id}:text/id.toml"), text, &mut errors) {
            texts.entry("id".to_owned()).or_default().extend(t);
        }
    }
    for id in &order {
        let Some(text) = sources.get(id).and_then(|f| f.get("text/en.toml")) else {
            continue;
        };
        if let Some(t) = parse_toml::<RawText>(&format!("{id}:text/en.toml"), text, &mut errors) {
            text_map.extend(t);
        }
    }

    // Setup comes from the last pack whose manifest names a setup file.
    let mut setup: Option<SetupDef> = None;
    for id in order.iter().rev() {
        let Some(m) = manifests.get(id) else { continue };
        let Some(setup_name) = &m.seed_setup else {
            continue;
        };
        let file = format!("{id}:{setup_name}");
        let Some(text) = sources.get(id).and_then(|f| f.get(setup_name)) else {
            errors.push(ContentError::new(
                &file,
                "setup file named in pack.toml was not found",
            ));
            break;
        };
        if let Some(raw) = parse_toml::<RawSetup>(&file, text, &mut errors) {
            let min_age = duration(
                dpy,
                &raw.founders.min_age,
                &file,
                "founders.min_age",
                &mut errors,
            );
            let max_age = duration(
                dpy,
                &raw.founders.max_age,
                &file,
                "founders.max_age",
                &mut errors,
            );
            if raw.founders.count < 2 || raw.founders.count > MAX_FOUNDERS {
                errors.push(ContentError::new(
                    &file,
                    format!("founders.count must be between 2 and {MAX_FOUNDERS}"),
                ));
            }
            if raw.founders.households == 0 || raw.founders.households > raw.founders.count {
                errors.push(ContentError::new(
                    &file,
                    "founders.households must be between 1 and the founder count",
                ));
            }
            if min_age > max_age {
                errors.push(ContentError::new(
                    &file,
                    "founders.min_age is above founders.max_age",
                ));
            }
            let ticks_per_year = calendar.ticks_per_year();
            let max_years = max_age / ticks_per_year.max(1);
            if raw.start_year == 0 || u64::from(raw.start_year) <= max_years {
                errors.push(ContentError::new(&file, format!("start_year must exceed the oldest founder's age ({max_years} years) so founders were born in a positive year")));
            }
            setup = Some(SetupDef {
                name_key: raw.name,
                start_year: raw.start_year,
                founder_count: raw.founders.count,
                founder_min_age: min_age,
                founder_max_age: max_age,
                households: raw.founders.households,
                money: raw.founders.money,
            });
        }
        break;
    }

    let (Some(mortality), Some(fertility), Some(courtship), Some(genetics), Some(setup)) =
        (mortality, fertility, courtship, genetics, setup)
    else {
        errors.push(ContentError::new("", "missing required sections: need mortality, fertility, courtship, [genetics] and a setup file"));
        return Err(ContentErrors(errors));
    };

    // 6b. MVP2 content: needs, actions, roles, goals, storylets, director, economy.
    let place_ids: Vec<String> = locations.iter().map(|l| l.id.clone()).collect();
    let trait_ids: Vec<String> = traits.iter().map(|t| t.id.clone()).collect();
    let extras = crate::mvp2::load(
        &order,
        &sources,
        dpy,
        &stages,
        &place_ids,
        &trait_ids,
        attraction_src,
        desire_src,
        &mut errors,
    );

    // 7. Text keys referenced by definitions must exist.
    let mut keys: Vec<&str> = vec![setup.name_key.as_str()];
    keys.extend(extras.needs.iter().map(|x| x.label.as_str()));
    keys.extend(extras.actions.iter().map(|x| x.label.as_str()));
    keys.extend(extras.roles.iter().map(|x| x.label.as_str()));
    keys.extend(extras.goals.iter().map(|x| x.label.as_str()));
    for st in &extras.storylets {
        if let Some((_, k)) = &st.chronicle {
            keys.push(k.as_str());
        }
        keys.extend(st.choices.iter().map(|c| c.label.as_str()));
    }
    keys.extend(stages.iter().map(|s| s.label.as_str()));
    keys.extend(genes.iter().map(|g| g.label.as_str()));
    keys.extend(traits.iter().map(|t| t.label.as_str()));
    keys.extend(locations.iter().map(|l| l.label.as_str()));
    for k in keys {
        if !text_map.contains_key(k) {
            errors.push(ContentError::new(
                "text/en.toml",
                format!("missing text key \"{k}\""),
            ));
        }
    }
    // Fertility age curve must be sane relative to stages.
    if fertility.pregnancy == 0 {
        errors.push(ContentError::new("", "pregnancy_duration must be positive"));
    }

    if !errors.is_empty() {
        return Err(ContentErrors(errors));
    }
    Ok(ContentDb {
        packs,
        content_hash,
        calendar,
        stages,
        mortality,
        fertility,
        courtship,
        genetics,
        genes,
        traits,
        names,
        locations,
        setup,
        text: text_map.clone(),
        texts: {
            let mut t = texts;
            t.insert("en".to_owned(), text_map);
            t
        },
        needs: extras.needs,
        actions: extras.actions,
        roles: extras.roles,
        goals: extras.goals,
        storylets: extras.storylets,
        director: extras.director,
        economy: extras.economy,
        symbols: extras.symbols,
        causes: extras.causes,
        attraction: extras.attraction,
        fertility_desire: extras.desire,
    })
}
