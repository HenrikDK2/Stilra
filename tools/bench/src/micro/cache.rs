//! Base executables cached by (commit, crate, profile, head's bench sources): a rerun of an
//! unchanged comparison skips the worktree reset, the overlay and cargo entirely.

use crate::common::repo;
use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::fmt::Write as _;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

/// Where the entry for this key lives.
pub fn entry(
    commit: &str,
    package: &str,
    profile: &str,
    head_root: &Path,
    directory: &Path,
) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    (commit, package, profile).hash(&mut hasher);

    for part in [
        PathBuf::from("libs/platform/microbench"),
        directory.join("benches"),
        directory.join("Cargo.toml"),
    ] {
        hash_tree(&head_root.join(part), &mut hasher);
    }

    repo::root()
        .join(".target/b/cache")
        .join(format!("{package}-{:016x}", hasher.finish()))
}

fn hash_tree(path: &Path, hasher: &mut DefaultHasher) {
    if path.is_dir() {
        let mut names: Vec<_> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        names.sort();

        for name in names {
            hash_tree(&name, hasher);
        }
    } else if let Ok(bytes) = fs::read(path) {
        path.file_name().hash(hasher);
        bytes.hash(hasher);
    }
}

/// The cached executables, when every one still exists.
pub fn load(entry: &Path) -> Option<BTreeMap<String, PathBuf>> {
    let text = fs::read_to_string(entry).ok()?;
    let found: BTreeMap<String, PathBuf> = text
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, path)| (name.to_owned(), PathBuf::from(path)))
        .collect();

    (!found.is_empty() && found.values().all(|path| path.exists())).then_some(found)
}

pub fn store(entry: &Path, targets: &BTreeMap<String, PathBuf>) {
    let text: String = targets.iter().fold(String::new(), |mut out, (name, path)| {
        let _ = writeln!(out, "{name}\t{}", path.display());
        out
    });

    if let Some(parent) = entry.parent() {
        let _ = fs::create_dir_all(parent);
    }

    let _ = fs::write(entry, text);
}
