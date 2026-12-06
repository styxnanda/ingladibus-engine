//! Cross-platform dev automation (docs/16 §9): `cargo xtask ci | check-layering`.

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, ExitCode};

use cargo_metadata::{DependencyKind, MetadataCommand};

/// Direct dependencies of one workspace package, split by kind.
#[derive(Debug, Default, Clone)]
struct Deps {
    /// Normal and build dependencies (they ship in the artifact).
    shipped: BTreeSet<String>,
    /// Every direct dependency, including dev-dependencies.
    all: BTreeSet<String>,
}

/// Forbidden direct dependencies: `(package, forbidden dependency, why)`.
const FORBIDDEN: &[(&str, &str, &str)] = &[
    (
        "ie-tui",
        "ie-sim",
        "docs/01 §3: the TUI reaches the sim only via ie-host and ie-protocol",
    ),
    (
        "ie-protocol",
        "ie-sim",
        "docs/01 §3: ie-protocol depends only on ie-types and serde",
    ),
    (
        "ie-tales",
        "ie-sim",
        "docs/01 §3: ie-tales works from ie-protocol data",
    ),
    (
        "ie-tales",
        "ie-persist",
        "docs/01 §3: ie-tales reads the save database read-only",
    ),
    (
        "ie-sim",
        "ie-tui",
        "CLAUDE.md: ie-sim must not depend on rendering crates",
    ),
    ("ie-sim", "ie-host", "CLAUDE.md: ie-sim is a pure library"),
    (
        "ie-sim",
        "ratatui",
        "CLAUDE.md: ie-sim must not depend on rendering/IO crates",
    ),
    (
        "ie-sim",
        "crossterm",
        "CLAUDE.md: ie-sim must not depend on rendering/IO crates",
    ),
];

/// Allow-lists: a package may ship only these direct dependencies.
const ALLOW_ONLY: &[(&str, &[&str], &str)] = &[(
    "ie-protocol",
    &["ie-types", "serde"],
    "docs/01 §3: ie-protocol depends only on ie-types and serde",
)];

fn check_layering_rules(graph: &BTreeMap<String, Deps>) -> Vec<String> {
    let mut violations = Vec::new();
    for (pkg, bad, why) in FORBIDDEN {
        if graph.get(*pkg).is_some_and(|d| d.all.contains(*bad)) {
            violations.push(format!("{pkg} must not depend directly on {bad} ({why})"));
        }
    }
    for (pkg, allowed, why) in ALLOW_ONLY {
        if let Some(d) = graph.get(*pkg) {
            for dep in d.shipped.iter().filter(|d| !allowed.contains(&d.as_str())) {
                violations.push(format!("{pkg} must not depend directly on {dep} ({why})"));
            }
        }
    }
    violations
}

fn workspace_graph() -> Result<BTreeMap<String, Deps>, String> {
    let meta = MetadataCommand::new()
        .no_deps()
        .exec()
        .map_err(|e| format!("cargo metadata failed: {e}"))?;
    let mut graph = BTreeMap::new();
    for pkg in meta.workspace_packages() {
        let mut deps = Deps::default();
        for d in &pkg.dependencies {
            deps.all.insert(d.name.clone());
            if d.kind != DependencyKind::Development {
                deps.shipped.insert(d.name.clone());
            }
        }
        graph.insert(pkg.name.to_string(), deps);
    }
    Ok(graph)
}

fn check_layering() -> Result<(), String> {
    let graph = workspace_graph()?;
    let violations = check_layering_rules(&graph);
    if violations.is_empty() {
        println!("layering OK ({} workspace packages checked)", graph.len());
        Ok(())
    } else {
        for v in &violations {
            eprintln!("layering violation: {v}");
        }
        Err(format!("{} layering violation(s)", violations.len()))
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    println!("\n$ {program} {}", args.join(" "));
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|e| format!("cannot run {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{program} {}` failed ({status})", args.join(" ")))
    }
}

fn has_nextest() -> bool {
    Command::new("cargo")
        .args(["nextest", "--version"])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn ci() -> Result<(), String> {
    run("cargo", &["fmt", "--all", "--", "--check"])?;
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    if has_nextest() {
        run(
            "cargo",
            &["nextest", "run", "--workspace", "--no-tests=pass"],
        )?;
    } else {
        eprintln!("cargo-nextest not found, falling back to cargo test");
        run("cargo", &["test", "--workspace", "--release"])?;
    }
    check_layering()?;
    println!("\nci OK");
    Ok(())
}

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1);
    let result = match cmd.as_deref() {
        Some("check-layering") => check_layering(),
        Some("ci") => ci(),
        _ => Err("usage: cargo xtask <ci | check-layering>".to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(entries: &[(&str, &[&str])]) -> BTreeMap<String, Deps> {
        entries
            .iter()
            .map(|(name, deps)| {
                let set: BTreeSet<String> = deps.iter().map(|d| (*d).to_string()).collect();
                (
                    (*name).to_string(),
                    Deps {
                        shipped: set.clone(),
                        all: set,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn clean_graph_passes() {
        let g = graph(&[
            ("ie-tui", &["ie-protocol", "ie-host"]),
            ("ie-protocol", &["ie-types", "serde"]),
            ("ie-sim", &["ie-types", "ie-content", "ie-protocol"]),
        ]);
        assert!(check_layering_rules(&g).is_empty());
    }

    #[test]
    fn tui_on_sim_fails() {
        let g = graph(&[("ie-tui", &["ie-protocol", "ie-sim"])]);
        assert_eq!(check_layering_rules(&g).len(), 1);
    }

    #[test]
    fn protocol_allow_list_fails_on_extra_dep() {
        let g = graph(&[("ie-protocol", &["ie-types", "rand"])]);
        assert_eq!(check_layering_rules(&g).len(), 1);
    }

    #[test]
    fn sim_on_ratatui_fails() {
        let g = graph(&[("ie-sim", &["ratatui", "crossterm"])]);
        assert_eq!(check_layering_rules(&g).len(), 2);
    }

    #[test]
    fn dev_dependency_counts_for_forbidden_but_not_allow_list() {
        let mut g = graph(&[("ie-protocol", &["ie-types"])]);
        if let Some(d) = g.get_mut("ie-protocol") {
            d.all.insert("proptest".to_string());
        }
        assert!(check_layering_rules(&g).is_empty());
    }
}
