//! Crates affected by this branch (port of tools/scripts/checks/scope.py and `affected_crates`).

use crate::checks::{scope, verified_references};
use crate::common::cargo::{self, Package};
use crate::common::repo;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// String-only selectors fall back to the full gate on any non-UTF-8 path.
pub fn branch_changes() -> Option<BTreeSet<String>> {
    text_paths(&scope::branch_changes()?)
}

pub(super) fn text_paths(paths: &scope::Changes) -> Option<BTreeSet<String>> {
    paths
        .iter()
        .map(|path| path.to_str().map(str::to_owned))
        .collect()
}

/// File names that are not crate sources and cannot affect a test: documentation.
fn is_prose(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "md")
        || path
            .components()
            .next()
            .is_some_and(|c| c.as_os_str() == "docs")
}

/// Affected package names for an explicit change list; None means the whole workspace.
pub fn affected_by(changes: &BTreeSet<String>, packages: &[Package]) -> Option<BTreeSet<String>> {
    if changes.iter().any(|change| global_change(change)) {
        return None;
    }

    // Keep the independent, fresh graph verification used by check-crates.
    let references = cargo::packages()
        .and_then(|list| verified_references(&list, false))
        .inspect_err(|error| eprintln!("{error}"))
        .ok()?;

    select(changes, packages, &references, repo::root())
}

/// Shared build or environment inputs require every test. A path under `tools/` belongs to its
/// crate; one no crate owns still widens through the missing-owner rule in [`explain`].
pub(super) fn global_change(change: &str) -> bool {
    let path = Path::new(change);
    let first = path.components().next().map(|part| part.as_os_str());

    scope::is_global(path)
        || path.file_name().is_some_and(|name| name == "build.rs")
        || first.is_some_and(|first| first == ".github")
        || path
            .parent()
            .is_some_and(|parent| parent.as_os_str().is_empty())
            && !is_prose(path)
}

/// Inputs that make the session journeys (tier 2) necessary: everything global, plus any tooling.
pub(super) fn session_input(change: &str) -> bool {
    global_change(change)
        || Path::new(change)
            .file_name()
            .is_some_and(|name| name == "Cargo.toml")
        || change.starts_with("tools/")
}

/// Crates whose tests the `changes` can alter: the owners of the changed files, the crates
/// reading them through `include_*`, and every reverse dependency (dev and build edges
/// included). None means run everything: a manifest, lockfile, build script, toolchain, nix or
/// tooling change, a Rust file no crate owns, or a file nothing is known to read.
pub fn select(
    changes: &BTreeSet<String>,
    packages: &[Package],
    references: &BTreeMap<String, Vec<String>>,
    root: &Path,
) -> Option<BTreeSet<String>> {
    explain(changes, packages, references, root, |_, _, _| {}).ok()
}

pub(super) fn explain(
    changes: &BTreeSet<String>,
    packages: &[Package],
    references: &scope::References,
    root: &Path,
    mut reason: impl FnMut(&str, &str, &str),
) -> Result<BTreeSet<String>, String> {
    let directories = scope::directories_at(packages, root);
    let mut affected = BTreeSet::new();
    for change in changes {
        if global_change(change) {
            return Err(format!("shared build or tooling input {change:?}"));
        }
        let readers = references.get(change);
        match scope::owner(Path::new(change), &directories) {
            Some(package) => {
                if affected.insert(package.name.clone()) {
                    reason(&package.name, "owns", change);
                }
            }
            None if is_prose(Path::new(change)) => {}
            None if readers.is_none() => return Err(format!("no owner or reader for {change:?}")),
            None => {}
        }
        for reader in readers.into_iter().flatten() {
            if affected.insert(reader.clone()) {
                reason(reader, "reads", change);
            }
        }
    }

    // Unit tests of a crate only see an upstream change through its direct callers.
    Ok(scope::direct_dependents(
        affected,
        packages,
        &directories,
        references,
        reason,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::cargo::Dependency;
    use std::path::PathBuf;

    fn package(name: &str, directory: &str, uses: &[(&str, &str)]) -> Package {
        Package {
            name: name.into(),
            edition: "2024".into(),
            manifest: PathBuf::from(format!("/r/{directory}/Cargo.toml")),
            dependencies: uses
                .iter()
                .map(|(dependency, kind)| Dependency {
                    name: (*dependency).into(),
                    kind: (*kind).into(),
                    req: "*".into(),
                    uses_default_features: true,
                })
                .collect(),
            targets: Vec::new(),
        }
    }

    /// keymap <- input <- wm <- osd (dev edge); colour apart.
    fn workspace() -> Vec<Package> {
        vec![
            package("keymap", "libs/keymap", &[]),
            package("colour", "libs/colour", &[]),
            package("input", "libs/input", &[("keymap", "normal")]),
            package("wm", "packages/stilra-wm", &[("input", "normal")]),
            package("osd", "packages/osd", &[("wm", "dev")]),
        ]
    }

    fn pick(paths: &[&str], references: &[(&str, &[&str])]) -> Option<Vec<String>> {
        let changes: BTreeSet<String> = paths.iter().map(|p| (*p).to_string()).collect();
        let references = references
            .iter()
            .map(|(path, readers)| {
                (
                    (*path).to_string(),
                    readers.iter().map(|r| (*r).to_string()).collect(),
                )
            })
            .collect();

        select(&changes, &workspace(), &references, Path::new("/r"))
            .map(|set| set.into_iter().collect())
    }

    #[test]
    fn leaf_crate_runs_its_direct_dependents_only() {
        assert_eq!(
            pick(&["libs/keymap/src/lib.rs"], &[]),
            Some(vec!["input".into(), "keymap".into()])
        );
    }

    #[test]
    fn mid_crate_skips_its_dependencies() {
        assert_eq!(
            pick(&["libs/input/src/map.rs"], &[]),
            Some(vec!["input".into(), "wm".into()])
        );
    }

    #[test]
    fn wm_reaches_journeys_through_the_dev_edge_only() {
        assert_eq!(
            pick(&["packages/stilra-wm/src/main.rs"], &[]),
            Some(vec!["osd".into(), "wm".into()])
        );
    }

    #[test]
    fn files_nothing_is_known_to_read_run_everything() {
        assert_eq!(pick(&["tools/scripts/dev/sandbox"], &[]), None);
        assert_eq!(pick(&["assets/unused.bin"], &[]), None);
        assert_eq!(pick(&["stray.rs"], &[]), None);
        assert_eq!(pick(&["tools/scripts/dev/dev"], &[]), None);
        assert_eq!(pick(&["nix/tests/session.nix"], &[]), None);
        assert_eq!(pick(&["libs/colour/build.rs"], &[]), None);
    }

    #[test]
    fn included_files_select_their_readers_and_prose_selects_nothing() {
        assert_eq!(
            pick(&["assets/icon.svg"], &[("assets/icon.svg", &["colour"])]),
            Some(vec!["colour".into()])
        );
        assert_eq!(
            pick(&["docs/development/checks.md", "README.md"], &[]),
            Some(Vec::new())
        );
    }

    #[test]
    fn workspace_manifests_run_everything_member_manifests_only_their_crate() {
        assert_eq!(pick(&["Cargo.lock"], &[]), None);
        assert_eq!(pick(&["Cargo.toml"], &[]), None);
        assert_eq!(pick(&["rust-toolchain.toml"], &[]), None);
        assert_eq!(
            pick(&["libs/colour/Cargo.toml", "README.md"], &[]),
            Some(vec!["colour".into()])
        );
    }
}
