//! Crates affected by this branch (port of scripts/checks/scope.py and `affected_crates`).

use crate::common::cargo::Package;
use crate::common::json::Json;
use crate::common::{process, repo};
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

fn split_nul(bytes: &[u8]) -> impl Iterator<Item = String> + '_ {
    bytes
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
}

/// Paths changed since the merge base with main, plus the working tree. None: unknown or empty.
pub fn branch_changes() -> Option<BTreeSet<String>> {
    for reference in ["main", "origin/main"] {
        let Ok(base) = process::stdout("git", &["merge-base", reference, "HEAD"]) else {
            continue;
        };

        let base = String::from_utf8_lossy(&base).trim().to_string();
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
        let paths: BTreeSet<String> = split_nul(&tracked).chain(split_nul(&untracked)).collect();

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

/// Affected package names; None means the whole workspace.
pub fn affected_set(packages: &[Package]) -> Option<BTreeSet<String>> {
    let changes = branch_changes()?;
    let references = crate_references()?;
    let root = repo::root();
    let directories: BTreeMap<PathBuf, &Package> = packages
        .iter()
        .filter_map(|p| Some((p.directory().strip_prefix(root).ok()?.to_path_buf(), p)))
        .collect();
    let mut affected = BTreeSet::new();

    for change in &changes {
        let path = Path::new(change);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string());
        let first = path.components().next().map(|c| c.as_os_str().to_owned());

        if name.is_some_and(|n| GLOBAL_NAMES.contains(&n.as_str()))
            || first.is_some_and(|f| f == ".cargo" || f == "nix")
        {
            return None;
        }

        match owner(path, &directories) {
            Some(package) => {
                affected.insert(package.name.clone());
            }
            None if path.extension().is_some_and(|e| e == "rs") => return None,
            None => {}
        }

        affected.extend(references.get(change).into_iter().flatten().cloned());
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

    for (path, readers) in &references {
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
