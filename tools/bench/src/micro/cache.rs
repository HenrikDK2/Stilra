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

// Cargo reuses an executable path across source revisions. Hash the contents
// without keeping entire binaries in memory.
fn digest(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut hash = crate::common::sha256::Sha256::default();
    let mut buf = [0; 16384];
    loop {
        let count = file.read(&mut buf).ok()?;
        if count == 0 {
            return Some(hash.hex());
        }
        hash.update(&buf[..count]);
    }
}

/// A malformed, legacy, partial or stale manifest is always a cache miss.
pub fn load(entry: &Path) -> Option<BTreeMap<String, PathBuf>> {
    let text = fs::read_to_string(entry).ok()?;
    let mut lines = text.lines();
    let count = lines.next()?.parse::<usize>().ok()?;
    let mut found = BTreeMap::new();
    for line in lines {
        let (name, rest) = line.split_once('\t')?;
        let (expected, path) = rest.split_once('\t')?;
        let path = PathBuf::from(path);
        if digest(&path)? != expected {
            return None;
        }
        found.insert(name.to_owned(), path);
    }
    (count > 0 && found.len() == count).then_some(found)
}

pub fn store(entry: &Path, targets: &BTreeMap<String, PathBuf>) {
    let mut text = format!("{}\n", targets.len());
    for (name, path) in targets {
        let Some(hash) = digest(path) else {
            return;
        };
        let _ = writeln!(text, "{name}\t{hash}\t{}", path.display());
    }
    if let Some(parent) = entry.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(entry, text);
}

#[test]
fn shared_cargo_binary_must_still_match_the_cached_key() {
    let dir = std::env::temp_dir().join(format!("stilra-micro-cache-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let binary = dir.join("output");
    let a = dir.join("A");
    let b = dir.join("B");
    let targets = BTreeMap::from([("bench".to_string(), binary.clone())]);
    fs::write(&binary, b"first").unwrap();
    store(&a, &targets);
    assert_eq!(load(&a).unwrap(), targets);
    fs::write(&binary, b"other").unwrap();
    store(&b, &targets);
    assert!(load(&a).is_none());
    assert_eq!(load(&b).unwrap(), targets);
    fs::write(&a, format!("bench\t{}", binary.display())).unwrap();
    assert!(load(&a).is_none());
    fs::remove_file(binary).unwrap();
    assert!(load(&b).is_none());
    fs::remove_dir_all(dir).unwrap();
}
