//! `affected`: the targeted tests and journeys a change calls for, as copy-pasteable commands.
//!
//! Changes are the given paths, else the branch against origin/dev plus uncommitted edits.
//! Crates come from the `gate --changed` selector (owners, include readers, reverse
//! dependents). A journey (`tests/journey_*.rs`, or such a file inside a grouped test binary
//! `tests/<group>/`, whose cases are then named `journey_*::case`) of an affected crate is listed when a session
//! input changed (`journey_needed`) and a changed path lies under one of its `Meta` paths (a
//! journey declaring none is listed only when its own crate changed).

use super::gate::journey_needed;
use super::scope::affected_by;
#[cfg(test)]
use super::scope::select;
use super::test_packages::packages;
use crate::checks::scope::changes;
use crate::common::cargo::Package;
use crate::common::{git, repo};
#[cfg(test)]
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

/// One journey test file: its package, `#[test]` names and the `Meta` paths it declares.
#[derive(Debug, PartialEq)]
struct Journey {
    package: String,
    names: Vec<String>,
    paths: Vec<String>,
}

/// Test function names and the strings of `paths: &[..]` in a journey source.
fn parse(text: &str) -> (Vec<String>, Vec<String>) {
    let mut names = Vec::new();
    let mut pending = false;
    for line in text.lines().map(str::trim) {
        if line == "#[test]" {
            pending = true;
        } else if pending && let Some(rest) = line.strip_prefix("fn ") {
            names.extend(rest.split('(').next().map(str::to_string));
            pending = false;
        }
    }
    names.retain(|name| name != "journey_catalog");

    let paths = text
        .split_once("paths: &[")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map(|(list, _)| {
            list.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    (names, paths)
}

fn under(change: &str, path: &str) -> bool {
    change == path
        || change
            .strip_prefix(path)
            .is_some_and(|r| r.starts_with('/'))
}

/// Journey files of `crates` whose `Meta` paths cover a change, or declaring none in a changed crate.
fn journeys(crates: &[&Package], changes: &BTreeSet<String>, root: &Path) -> Vec<Journey> {
    let mut found = Vec::new();
    for package in crates {
        let own = package
            .directory()
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .unwrap_or("");
        let owns = changes.iter().any(|c| under(c, own));
        let tests = package.directory().join("tests");
        let mut files = crate::common::scan::files_with_extension(&tests, "rs");
        files.sort_unstable();
        for file in files.iter().filter(|f| {
            f.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("journey_"))
        }) {
            let (mut names, paths) = parse(&std::fs::read_to_string(file).unwrap_or_default());
            if file.parent() != Some(tests.as_path()) {
                let module = file.file_stem().and_then(|n| n.to_str()).unwrap_or("");
                names = names.iter().map(|n| format!("{module}::{n}")).collect();
            }
            let hit = paths.is_empty() && owns
                || paths.iter().any(|p| changes.iter().any(|c| under(c, p)));
            if hit && !names.is_empty() {
                found.push(Journey {
                    package: package.name.clone(),
                    names,
                    paths,
                });
            }
        }
    }
    found
}

/// `just test-crates` lines: all crates once, then one `--exact` line per journey package.
fn commands(crates: &[&str], journeys: &[Journey]) -> Vec<String> {
    let flags: Vec<String> = crates.iter().map(|c| format!("-p {c}")).collect();
    let mut lines = vec![format!("just test-crates {}", flags.join(" "))];
    let owners: BTreeSet<&str> = journeys.iter().map(|j| j.package.as_str()).collect();
    for package in owners {
        let names: Vec<&str> = journeys
            .iter()
            .filter(|j| j.package == package)
            .flat_map(|j| j.names.iter().map(String::as_str))
            .collect();
        lines.push(format!(
            "just test-crates -p {package} -- --exact {}",
            names.join(" ")
        ));
    }
    lines
}

/// Changed paths: explicit, else merge base with origin/dev (falling back to main) and edits.
fn changed(explicit: &[String]) -> Option<(BTreeSet<String>, String)> {
    if !explicit.is_empty() {
        let set = explicit
            .iter()
            .map(|p| p.trim_start_matches("./").to_string())
            .collect();
        return Some((set, "given paths".into()));
    }
    let base = git::output(&["merge-base", "refs/remotes/origin/dev", "HEAD"]).ok();
    let (paths, label) = match base {
        Some(base) => (changes::changed_since(&base).ok()?, "origin/dev"),
        None => (changes::branch_changes()?, "main"),
    };
    let text: BTreeSet<String> = paths
        .iter()
        .filter_map(|p| p.to_str().map(str::to_string))
        .collect();
    Some((text, format!("{label} + uncommitted")))
}

/// The report lines for `changes`.
fn report(changes: &BTreeSet<String>, packages: &[Package], root: &Path) -> Vec<String> {
    render(changes, packages, root, affected_by(changes, packages))
}

/// [`report`] for an already computed selection (`None` widens to the whole workspace).
fn render(
    changes: &BTreeSet<String>,
    packages: &[Package],
    root: &Path,
    names: Option<BTreeSet<String>>,
) -> Vec<String> {
    let Some(names) = names else {
        // The selector is unsure: widen exactly as `test-crates --changed` does.
        let found = if journey_needed(&Some(changes.clone())) {
            "session journeys follow in `just journey`"
        } else {
            "no session journeys"
        };
        return vec![
            format!("shared build or tooling input: whole workspace ({found})"),
            "just test-crates".into(),
        ];
    };
    // perf-ok: `names` is a BTreeSet; the lookup is logarithmic
    let crates: Vec<&Package> = packages
        .iter()
        .filter(|p| names.contains(p.name.as_str()))
        .collect();
    if crates.is_empty() {
        return vec!["no affected crates: nothing to test".into()];
    }
    let found = if journey_needed(&Some(changes.clone())) {
        journeys(&crates, changes, root)
    } else {
        Vec::new()
    };
    let mut notes = Vec::new();
    let listed: Vec<&str> = crates.iter().map(|p| p.name.as_str()).collect();
    let count: usize = found.iter().map(|j| j.names.len()).sum();
    notes.push(format!("{} crates, {count} journeys", listed.len()));
    notes.extend(commands(&listed, &found));
    notes
}

pub fn run(arguments: &[String]) -> ExitCode {
    let Some((paths, label)) = changed(arguments) else {
        eprintln!("affected: no changes found; pass paths");
        return ExitCode::FAILURE;
    };
    let list = match packages() {
        Ok(list) => list,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    println!("{} changed files ({label})", paths.len());
    for line in report(&paths, &list, repo::root()) {
        println!("{line}");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = r#"
const M: Meta = Meta {
    paths: &[
        "packages/stilra-wm/main/src/render",
        "libs/platform/sys-vulkan",
    ],
    clock: Clock::Virtual,
};

#[test]
fn wm_render() {}

#[test]
#[ignore]
fn journey_catalog() {}
"#;

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn journey_source_yields_names_and_meta_paths() {
        let (names, paths) = parse(SOURCE);
        assert_eq!(names, ["wm_render"]);
        assert_eq!(
            paths,
            [
                "packages/stilra-wm/main/src/render",
                "libs/platform/sys-vulkan"
            ]
        );
        assert_eq!(parse("fn plain() {}"), (vec![], vec![]));
    }

    #[test]
    fn paths_match_on_directory_boundaries() {
        assert!(under(
            "packages/stilra-wm/main/src/render/a.rs",
            "packages/stilra-wm/main/src/render"
        ));
        assert!(under("a/b.rs", "a/b.rs"));
        assert!(!under(
            "packages/stilra-wm/main/src/renderer.rs",
            "packages/stilra-wm/main/src/render"
        ));
    }

    #[test]
    fn commands_group_journeys_per_package() {
        let journey = |package: &str, names: &[&str]| Journey {
            package: package.into(),
            names: names.iter().map(|n| n.to_string()).collect(),
            paths: Vec::new(),
        };
        let lines = commands(
            &["json", "wm"],
            &[journey("wm", &["a", "b"]), journey("wm", &["c"])],
        );
        assert_eq!(
            lines,
            [
                "just test-crates -p json -p wm",
                "just test-crates -p wm -- --exact a b c"
            ]
        );
        assert_eq!(commands(&["json"], &[]), ["just test-crates -p json"]);
    }

    #[test]
    fn docs_only_changes_have_nothing_to_test() {
        // Hermetic: the selection comes from `select` with no packages, never from cargo metadata.
        let changes = set(&["docs/development/checks.md"]);
        let names = select(&changes, &[], &BTreeMap::new(), Path::new("/r"));
        let lines = render(&changes, &[], Path::new("/r"), names);
        assert_eq!(lines, ["no affected crates: nothing to test"]);
    }
}
