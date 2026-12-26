//! `affected`: the targeted tests and journeys a change calls for, as copy-pasteable commands.
//!
//! Changes are the given paths, else the branch against origin/dev plus uncommitted edits.
//! Crates use the gate selector. Each journey uses its own effective case paths and Cargo test
//! target, including inherited paths and modules of grouped test binaries.

mod units;

pub(crate) use units::UNIT_FILTER;

use super::gate::journey_needed;
use super::scope::affected_by;
#[cfg(test)]
use super::scope::select;
use super::test_packages::packages;
use crate::checks::{journey_meta, scope::changes};
use crate::common::cargo::Package;
use crate::common::{Result, git, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::ExitCode;

/// A named journey in its package and integration test binary.
#[derive(Debug, PartialEq)]
struct Journey {
    package: String,
    binary: String,
    name: String,
}

fn under(change: &str, path: &str) -> bool {
    Path::new(change).starts_with(path)
}

fn binary_for<'a>(package: &'a Package, file: &Path) -> Option<(&'a str, String)> {
    let targets = || {
        package
            .targets
            .iter()
            .filter(|target| target.kinds.iter().any(|kind| kind == "test"))
    };
    if let Some(target) = targets().find(|target| target.source == file) {
        return Some((&target.name, String::new()));
    }

    let target = targets()
        .filter(|target| target.source.ends_with("main.rs"))
        .filter_map(|target| Some((target, target.source.parent()?)))
        .filter(|(_, dir)| file.starts_with(dir))
        .max_by_key(|(_, dir)| dir.components().count())?;
    let relative = file.strip_prefix(target.1).ok()?;
    let mut module = relative.with_extension("");
    if module.ends_with("mod") {
        module.pop();
    }

    let prefix = module
        .iter()
        .map(|name| name.to_str())
        .collect::<Option<Vec<_>>>()?
        .join("::");
    Some((&target.0.name, prefix))
}

fn definitions(package: &Package) -> Result<Vec<(std::path::PathBuf, journey_meta::Case)>> {
    let tests = package.directory().join("tests");
    if !tests
        .try_exists()
        .map_err(|error| format!("{}: {error}", tests.display()))?
    {
        return Ok(Vec::new());
    }

    let mut definitions = Vec::new();
    for file in crate::common::scan::files_with_extension(&tests, "rs")? {
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        definitions.extend(
            journey_meta::cases(&text)
                .into_iter()
                .map(|case| (file.clone(), case)),
        );
    }
    Ok(definitions)
}

fn journeys(packages: &[Package], changes: &BTreeSet<String>, root: &Path) -> Result<Vec<Journey>> {
    let mut journeys = Vec::new();
    for package in packages {
        let relative = package
            .directory()
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str);
        let owns = relative.is_some_and(|own| changes.iter().any(|change| under(change, own)));
        let definitions = definitions(package)?;
        for (file, case) in &definitions {
            let Some(name) = &case.name else {
                continue;
            };

            let lookup = |constant: &str| {
                definitions
                    .iter()
                    .find(|(owner, case)| owner == file && case.constant() == constant)
                    .or_else(|| {
                        let mut candidates = definitions
                            .iter()
                            .filter(|(_, case)| case.constant() == constant);
                        let first = candidates.next()?;
                        candidates.next().is_none().then_some(first)
                    })
                    .map(|(_, case)| case)
            };
            let hit = case.paths(lookup).is_none_or(|paths| {
                (owns && paths.is_empty())
                    || paths
                        .iter()
                        .any(|path| changes.iter().any(|change| under(change, path)))
            });
            if !hit {
                continue;
            }

            let (binary, module) = binary_for(package, file)
                .ok_or_else(|| format!("{}: no Cargo test target for {name}", file.display()))?;
            let name = if module.is_empty() {
                name.clone()
            } else {
                format!("{module}::{name}")
            };

            journeys.push(Journey {
                package: package.name.clone(),
                binary: binary.to_owned(),
                name,
            });
        }
    }
    Ok(journeys)
}

/// Print crate coverage first and one exact-filter invocation per journey binary.
fn commands(crates: &[&str], journeys: &[Journey]) -> Vec<String> {
    let flags: Vec<String> = crates.iter().map(|c| format!("-p {c}")).collect();
    let mut lines = vec![format!("just test-crates {}", flags.join(" "))];
    let mut by_binary = BTreeMap::<_, Vec<_>>::new();
    for journey in journeys {
        by_binary
            .entry((&journey.package, &journey.binary))
            .or_default()
            .push(journey.name.as_str());
    }

    for ((package, binary), names) in by_binary {
        let tests = names.join(" ");
        lines.push(format!(
            "just test-crates -p {package} --test {binary} -- --exact {tests}"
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
    let text = super::scope::text_paths(&paths)?;
    Some((text, format!("{label} + uncommitted")))
}

/// The report lines for `changes`.
fn report(changes: &BTreeSet<String>, packages: &[Package], root: &Path) -> Result<Vec<String>> {
    render(changes, packages, root, affected_by(changes, packages))
}

/// [`report`] for an already computed selection (`None` widens to the whole workspace).
fn render(
    changes: &BTreeSet<String>,
    packages: &[Package],
    root: &Path,
    names: Option<BTreeSet<String>>,
) -> Result<Vec<String>> {
    let Some(names) = names else {
        // The selector is unsure: widen exactly as `test-crates --changed` does.
        let mut lines = vec![
            "shared build or tooling input: whole workspace".into(),
            "just test-crates --no-doc".into(),
        ];
        if journey_needed(&Some(changes.clone())) {
            lines.push("just journey".into());
        }

        return Ok(lines);
    };
    // perf-ok: `names` is a BTreeSet; the lookup is logarithmic
    let crates: Vec<&Package> = packages
        .iter()
        .filter(|p| names.contains(p.name.as_str()))
        .collect();
    if crates.is_empty() {
        return Ok(vec!["no affected crates: nothing to test".into()]);
    }
    let found = if journey_needed(&Some(changes.clone())) {
        journeys(packages, changes, root)?
    } else {
        Vec::new()
    };
    let mut notes = Vec::new();
    let listed: Vec<&str> = crates.iter().map(|p| p.name.as_str()).collect();
    let count = found.len();
    notes.push(format!("{} crates, {count} journeys", listed.len()));
    notes.extend(commands(&listed, &found));
    Ok(notes)
}

pub fn run(arguments: &[String]) -> ExitCode {
    if let Some(paths) = arguments.strip_prefix(&["--units".into()]) {
        return crate::common::finish(units::run(paths));
    }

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
    match report(&paths, &list, repo::root()) {
        Ok(lines) => lines.into_iter().for_each(|line| println!("{line}")),
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|p| p.to_string()).collect()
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
    fn commands_scope_each_journey_to_its_binary() {
        let journey = |binary: &str, name: &str| Journey {
            package: "wm".into(),
            binary: binary.into(),
            name: name.into(),
        };
        let lines = commands(
            &["json", "wm"],
            &[
                journey("first", "a"),
                journey("first", "b"),
                journey("second", "a"),
            ],
        );
        assert_eq!(
            lines,
            [
                "just test-crates -p json -p wm",
                "just test-crates -p wm --test first -- --exact a b",
                "just test-crates -p wm --test second -- --exact a",
            ]
        );
        assert_eq!(commands(&["json"], &[]), ["just test-crates -p json"]);
    }

    #[test]
    fn wide_selection_prints_runnable_test_and_session_commands() {
        let changes = set(&["Cargo.lock"]);
        let lines = render(&changes, &[], Path::new("/r"), None).unwrap();
        assert_eq!(lines[1..], ["just test-crates --no-doc", "just journey"]);
    }

    #[test]
    fn docs_only_changes_have_nothing_to_test() {
        // Hermetic: the selection comes from `select` with no packages, never from cargo metadata.
        let changes = set(&["docs/development/checks.md"]);
        let names = select(&changes, &[], &BTreeMap::new(), Path::new("/r"));
        let lines = render(&changes, &[], Path::new("/r"), names).unwrap();
        assert_eq!(lines, ["no affected crates: nothing to test"]);
    }
}
