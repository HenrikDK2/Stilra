//! Which crates a change touches, with the workspace fallback rules.
//!
//! `affected` is None for the whole workspace: a global file, Rust without an owning crate, or
//! no usable git base. Otherwise it is the owning crates, the crates reading an include file
//! that changed, and every crate depending on those.

use super::crates;
use crate::common::cargo::{self, Package};
use crate::common::repo;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[cfg(test)]
mod tests;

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

pub mod changes;
pub use changes::{branch_changes, changed_files};

pub fn directories(packages: &[Package]) -> Directories {
    directories_at(packages, repo::root())
}

pub fn directories_at(packages: &[Package], root: &Path) -> Directories {
    packages
        .iter()
        .filter_map(|package| {
            let relative = package.directory().strip_prefix(root).ok()?;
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

/// A change that affects every crate: a toolchain, lint or workspace file. A member crate's own
/// `Cargo.toml` (or lint config) only changes that crate, so it seeds its owner instead.
pub fn is_global(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    let first = path.iter().next().and_then(|part| part.to_str());
    let nested_manifest = name == Some("Cargo.toml") && path.components().count() > 1;

    matches!(first, Some(".cargo" | "nix"))
        || (!nested_manifest && name.is_some_and(|name| GLOBAL_NAMES.contains(&name)))
}

/// Reverse dependents one edge out (Cargo and include readers): the crates that call the seeds.
pub fn direct_dependents(
    seeds: BTreeSet<String>,
    packages: &[Package],
    directories: &Directories,
    references: &References,
    mut explain: impl FnMut(&str, &str, &str),
) -> BTreeSet<String> {
    let mut affected = seeds.clone();
    for (name, kind, reader) in reverse_edges(packages, directories, references) {
        if seeds.contains(name) && affected.insert(reader.to_owned()) {
            explain(reader, kind, name);
        }
    }
    affected
}

/// `(dependency, edge kind, reader)` for every Cargo dependency and include edge.
fn reverse_edges<'a>(
    packages: &'a [Package],
    directories: &'a Directories,
    references: &'a References,
) -> Vec<(&'a str, &'a str, &'a str)> {
    let cargo = packages.iter().flat_map(|package| {
        package.dependencies.iter().map(|dependency| {
            (
                dependency.name.as_str(),
                dependency.kind.as_str(),
                package.name.as_str(),
            )
        })
    });
    let includes = references.iter().flat_map(|(file, readers)| {
        let owner = owner(Path::new(file), directories);
        readers
            .iter()
            .filter_map(move |reader| owner.map(|m| (m.name.as_str(), "include", reader.as_str())))
    });
    cargo.chain(includes).collect()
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
    Some(dependents(
        seeds,
        packages,
        directories,
        references,
        |_, _, _| {},
    ))
}

/// Expand all reverse Cargo and include edges. The observer sees one reason per new crate.
pub fn dependents(
    seeds: BTreeSet<String>,
    packages: &[Package],
    directories: &Directories,
    references: &References,
    mut explain: impl FnMut(&str, &str, &str),
) -> BTreeSet<String> {
    let mut readers_of: BTreeMap<&str, BTreeMap<&str, &str>> = BTreeMap::new();

    for package in packages {
        for dependency in &package.dependencies {
            readers_of
                .entry(&dependency.name)
                .or_default()
                .insert(&package.name, &dependency.kind);
        }
    }

    for (file, readers) in references {
        if let Some(member) = owner(Path::new(file), directories) {
            readers_of
                .entry(&member.name)
                .or_default()
                .extend(readers.iter().map(|r| (r.as_str(), "include")));
        }
    }

    let mut affected = seeds.clone();
    let mut queue: Vec<String> = seeds.into_iter().collect();

    while let Some(name) = queue.pop() {
        for (&reader, &kind) in readers_of.get(name.as_str()).into_iter().flatten() {
            if affected.insert(reader.to_owned()) {
                explain(reader, kind, &name);
                queue.push(reader.to_owned());
            }
        }
    }

    affected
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
                let mut out = std::io::stdout().lock();
                for path in found {
                    if let Err(error) = out
                        .write_all(path.as_os_str().as_bytes())
                        .and_then(|()| out.write_all(&[0]))
                    {
                        eprintln!("scope changes: {error}");
                        return ExitCode::FAILURE;
                    }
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
