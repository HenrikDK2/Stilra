//! Which crates a change touches, with the workspace fallback rules.
//!
//! `affected` is None for the whole workspace: a global file, Rust without an owning crate, or
//! no usable git base. Otherwise it is the owning crates, the crates reading an include file
//! that changed, and every crate depending on those.

use super::crates;
use crate::common::cargo::{self, Package};
use crate::common::{Result, git, process, repo};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub type Changes = BTreeSet<PathBuf>;
pub type References = BTreeMap<String, Vec<String>>;

const GLOBAL_NAMES: &[&str] = &[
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

pub struct Member {
    pub name: String,
    pub edition: String,
}

/// Relative crate directory -> crate.
pub type Directories = BTreeMap<PathBuf, Member>;

fn paths(args: &[&str]) -> Result<Vec<PathBuf>> {
    let bytes = process::stdout("git", args)?;

    Ok(bytes
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| PathBuf::from(String::from_utf8_lossy(name).into_owned()))
        .collect())
}

fn changed_since(base: &str) -> Result<Changes> {
    let diff = ["diff", "--no-ext-diff", "--no-renames", "--name-only", "-z"];
    let mut args = diff.to_vec();
    args.push(base);
    let mut found: Changes = paths(&args)?.into_iter().collect();
    found.extend(paths(&["ls-files", "-z", "-o", "--exclude-standard"])?);

    Ok(found)
}

/// Paths changed since the merge base with main (else HEAD), plus untracked files.
pub fn changed_files() -> Option<Changes> {
    let base = git::output(&["merge-base", "main", "HEAD"]).unwrap_or_else(|_| "HEAD".to_string());

    changed_since(&base).ok()
}

/// Paths changed since the merge base with main or origin/main; None when unknown or empty.
pub fn branch_changes() -> Option<Changes> {
    for reference in ["main", "origin/main"] {
        if let Ok(base) = git::output(&["merge-base", reference, "HEAD"]) {
            return changed_since(&base).ok().filter(|found| !found.is_empty());
        }
    }

    None
}

pub fn directories(packages: &[Package]) -> Directories {
    packages
        .iter()
        .filter_map(|package| {
            let relative = repo::relative(package.directory())?;
            let member = Member {
                name: package.name.clone(),
                edition: package.edition.clone(),
            };

            Some((relative.to_path_buf(), member))
        })
        .collect()
}

pub fn owner<'a>(path: &Path, directories: &'a Directories) -> Option<&'a Member> {
    path.ancestors()
        .skip(1)
        .find_map(|parent| directories.get(parent))
}

/// A change that affects every crate: a toolchain, lint or workspace file.
pub fn is_global(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    let first = path.iter().next().and_then(|part| part.to_str());

    name.is_some_and(|name| GLOBAL_NAMES.contains(&name)) || matches!(first, Some(".cargo" | "nix"))
}

fn seeds(
    changes: &Changes,
    directories: &Directories,
    references: &References,
) -> Option<BTreeSet<String>> {
    let mut seeds = BTreeSet::new();

    for path in changes {
        if is_global(path) {
            return None;
        }

        match owner(path, directories) {
            Some(member) => {
                seeds.insert(member.name.clone());
            }
            None if path.extension().is_some_and(|ext| ext == "rs") => return None,
            None => {}
        }

        if let Some(readers) = path.to_str().and_then(|key| references.get(key)) {
            seeds.extend(readers.iter().cloned());
        }
    }

    Some(seeds)
}

pub fn affected_crates(
    changes: &Changes,
    packages: &[Package],
    directories: &Directories,
    references: &References,
) -> Option<BTreeSet<String>> {
    let seeds = seeds(changes, directories, references)?;
    let mut readers_of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for package in packages {
        for dependency in &package.dependencies {
            readers_of
                .entry(dependency.name.clone())
                .or_default()
                .insert(package.name.clone());
        }
    }

    for (file, readers) in references {
        if let Some(member) = owner(Path::new(file), directories) {
            readers_of
                .entry(member.name.clone())
                .or_default()
                .extend(readers.iter().cloned());
        }
    }

    let mut affected = seeds.clone();
    let mut queue: Vec<String> = seeds.into_iter().collect();

    while let Some(name) = queue.pop() {
        for reader in readers_of.get(&name).into_iter().flatten() {
            if affected.insert(reader.clone()) {
                queue.push(reader.clone());
            }
        }
    }

    Some(affected)
}

/// Affected crate names for `changes`; None: the whole workspace or unknown.
pub fn affected_set(changes: Option<&Changes>) -> Option<BTreeSet<String>> {
    let changes = changes?;
    let packages = cargo::packages().ok()?;
    affected_members(changes, &packages)
}

pub fn affected_members(changes: &Changes, packages: &[Package]) -> Option<BTreeSet<String>> {
    let references = crates::references(packages).ok()?;

    affected_crates(changes, packages, &directories(packages), &references)
}

/// `scope changes` prints the branch's paths NUL-separated; `scope affected` prints the affected
/// crate names. Exit 3: unknown or the whole workspace.
pub fn run(args: &[String]) -> ExitCode {
    let changes = branch_changes();

    match args.first().map(String::as_str) {
        Some("changes") => match changes {
            Some(found) => {
                for path in found {
                    print!("{}\0", path.display());
                }

                ExitCode::SUCCESS
            }
            None => ExitCode::from(3),
        },
        Some("affected") => match affected_set(changes.as_ref()) {
            Some(names) => {
                for name in names {
                    println!("{name}");
                }

                ExitCode::SUCCESS
            }
            None => ExitCode::from(3),
        },
        _ => {
            eprintln!("usage: scope changes|affected");
            ExitCode::from(2)
        }
    }
}
