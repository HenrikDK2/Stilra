//! Crates affected by this branch (port of scripts/checks/scope.py and `affected_crates`).

use crate::common::cargo::Package;
use crate::common::json::Json;
use crate::common::{git, process, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const GLOBAL_NAMES: [&str; 10] = [
    "Cargo.toml",
    "Cargo.lock",
    ".clippy.toml",
    "clippy.toml",
    ".rustfmt.toml",
    "rustfmt.toml",
    "rust-toolchain",
    "rust-toolchain.toml",
    "flake.nix",
    "flake.lock",
];

/// Paths changed since the merge base with main, plus the working tree. None: unknown or empty.
pub fn branch_changes() -> Option<BTreeSet<String>> {
    for reference in git::MAIN_REFS {
        let Ok(base) = git::output(&["merge-base", reference, "HEAD"]) else {
            continue;
        };
        let tracked = process::stdout(
            "git",
            &[
                "diff",
                "--no-ext-diff",
                "--no-renames",
                "--name-only",
                "-z",
                &base,
            ],
        )
        .ok()?;
        let untracked =
            process::stdout("git", &["ls-files", "-z", "-o", "--exclude-standard"]).ok()?;
        // This selector needs string keys. Unknown names require the full gate.
        let paths: BTreeSet<String> = [
            std::str::from_utf8(&tracked).ok()?,
            std::str::from_utf8(&untracked).ok()?,
        ]
        .into_iter()
        .flat_map(|names| names.split('\0'))
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect();

        return if paths.is_empty() { None } else { Some(paths) };
    }

    None
}

fn owner<'a>(path: &Path, directories: &'a BTreeMap<PathBuf, &Package>) -> Option<&'a Package> {
    path.ancestors()
        .skip(1)
        .find_map(|parent| directories.get(parent).copied())
}

/// `crate_references`: included file -> crates reading it, from `stilra-dev check-crates`.
fn crate_references() -> Option<BTreeMap<String, Vec<String>>> {
    let file = repo::root().join(format!(
        ".target/tmp/references-{}.json",
        std::process::id()
    ));
    std::fs::create_dir_all(file.parent()?).ok()?;
    let exe = std::env::current_exe().ok()?;
    let status = std::process::Command::new(exe)
        .args(["check-crates", "--references"])
        .arg(&file)
        .current_dir(repo::root())
        .stdout(std::process::Stdio::null())
        .status()
        .ok()?;
    let text = std::fs::read_to_string(&file).ok();
    let _ = std::fs::remove_file(&file);

    if !status.success() {
        return None;
    }

    let json = Json::parse(&text?).ok()?;

    Some(
        json.fields()
            .iter()
            .map(|(path, readers)| {
                let names = readers.items().iter().filter_map(Json::as_str);

                (path.clone(), names.map(str::to_string).collect())
            })
            .collect(),
    )
}

/// Top-level directories whose change can alter any crate's build or test: run everything.
const GLOBAL_DIRECTORIES: [&str; 5] = [".cargo", "nix", "tools", "scripts", ".github"];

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

    let references = crate_references()?;

    select(changes, packages, &references, repo::root())
}

/// Shared build, tooling or environment inputs require every test and session journey.
pub(super) fn global_change(change: &str) -> bool {
    let path = Path::new(change);
    let name = path.file_name().and_then(|name| name.to_str());
    let first = path.components().next().map(|part| part.as_os_str());

    name.is_some_and(|name| GLOBAL_NAMES.contains(&name) || name == "build.rs")
        || first.is_some_and(|first| GLOBAL_DIRECTORIES.iter().any(|dir| first == *dir))
        || path
            .parent()
            .is_some_and(|parent| parent.as_os_str().is_empty())
            && !is_prose(path)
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
    let directories: BTreeMap<PathBuf, &Package> = packages
        .iter()
        .filter_map(|p| Some((p.directory().strip_prefix(root).ok()?.to_path_buf(), p)))
        .collect();
    let mut affected = BTreeSet::new();

    for change in changes {
        let path = Path::new(change);

        if global_change(change) {
            return None;
        }

        let readers = references.get(change);

        match owner(path, &directories) {
            Some(package) => {
                affected.insert(package.name.clone());
            }
            None if is_prose(path) => {}
            None if readers.is_none() => return None,
            None => {}
        }

        affected.extend(readers.into_iter().flatten().cloned());
    }

    let mut reverse: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for package in packages {
        for dependency in &package.dependencies {
            reverse
                .entry(dependency.name.clone())
                .or_default()
                .insert(package.name.clone());
        }
    }

    for (path, readers) in references {
        if let Some(package) = owner(Path::new(path), &directories) {
            reverse
                .entry(package.name.clone())
                .or_default()
                .extend(readers.iter().cloned());
        }
    }

    let mut pending: Vec<String> = affected.iter().cloned().collect();

    while let Some(name) = pending.pop() {
        for dependent in reverse.get(&name).into_iter().flatten() {
            if affected.insert(dependent.clone()) {
                pending.push(dependent.clone());
            }
        }
    }

    Some(affected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::cargo::Dependency;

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
            package("wm", "packages/wm", &[("input", "normal")]),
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
    fn leaf_crate_runs_every_reverse_dependency() {
        assert_eq!(
            pick(&["libs/keymap/src/lib.rs"], &[]),
            Some(vec![
                "input".into(),
                "keymap".into(),
                "osd".into(),
                "wm".into()
            ])
        );
    }

    #[test]
    fn mid_crate_skips_its_dependencies() {
        assert_eq!(
            pick(&["libs/input/src/map.rs"], &[]),
            Some(vec!["input".into(), "osd".into(), "wm".into()])
        );
    }

    #[test]
    fn wm_reaches_journeys_through_the_dev_edge_only() {
        assert_eq!(
            pick(&["packages/wm/src/main.rs"], &[]),
            Some(vec!["osd".into(), "wm".into()])
        );
    }

    #[test]
    fn files_nothing_is_known_to_read_run_everything() {
        assert_eq!(pick(&["scripts/dev/sandbox"], &[]), None);
        assert_eq!(pick(&["assets/unused.bin"], &[]), None);
        assert_eq!(pick(&["stray.rs"], &[]), None);
        assert_eq!(pick(&["tools/dev/src/main.rs"], &[]), None);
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
    fn manifests_and_lockfile_run_everything() {
        assert_eq!(pick(&["Cargo.lock"], &[]), None);
        assert_eq!(pick(&["Cargo.toml"], &[]), None);
        assert_eq!(pick(&["libs/colour/Cargo.toml", "README.md"], &[]), None);
        assert_eq!(pick(&["rust-toolchain.toml"], &[]), None);
    }
}
