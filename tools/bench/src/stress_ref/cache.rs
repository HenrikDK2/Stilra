//! Reusable release-build worktrees keyed by base commit and build environment.
//!
//! A repeat run against the same base reuses the entry's `.target`, so Cargo finds the release
//! build up to date. Any problem with an entry falls back to a fresh, uncached worktree.

use super::{command, paths::Paths, revision};
use crate::common::sha256::Sha256;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

const MAX_ENTRIES: u64 = 3;
const MAX_GIB: u64 = 40;

/// `STILRA_STRESS_CACHE=0` bypasses the cache (also `STILRA_STRESS_CACHE_DIR` and `_GIB` tune it).
fn disabled() -> bool {
    std::env::var("STILRA_STRESS_CACHE").is_ok_and(|v| v == "0")
}

fn base() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("STILRA_STRESS_CACHE_DIR").filter(|v| !v.is_empty()) {
        return Some(dir.into());
    }
    let home = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
    Some(home.join("stilra/stress-build"))
}

/// The commit pins sources and `flake.lock`; the rest changes the binary without changing the commit.
fn key(root: &Path, revision: &str) -> String {
    let mut digest = Sha256::default();
    let rustc = Command::new("rustc")
        .arg("-vV")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let flags = [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_BUILD_RUSTFLAGS",
    ]
    .map(|name| std::env::var(name).unwrap_or_default());
    let parts = [
        "stress-build-v1",
        revision,
        &root.to_string_lossy(),
        std::env::consts::ARCH,
        &rustc,
        &flags.join("\0"),
    ];
    for part in parts {
        digest.update(part.as_bytes());
        digest.update(&[0]);
    }
    digest.hex()[..32].into()
}

fn touch(entry: &Path) {
    let _ = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(entry.join("used"))
        .and_then(|file| file.set_modified(SystemTime::now()));
}

fn reusable(tree: &Path, revision: &str, log: &Path) -> bool {
    tree.join(".git").exists()
        && command::git(tree, &["rev-parse", "HEAD"], log).is_ok_and(|head| head == revision)
        && command::git(
            tree,
            &["status", "--porcelain", "--untracked-files=normal"],
            log,
        )
        .is_ok_and(|status| status.is_empty())
}

fn discard(paths: &Paths, entry: &Path) {
    let _ = fs::remove_dir_all(entry);
    let _ = command::git(
        &paths.root,
        &["worktree", "prune"],
        &paths.directory.join("setup.log"),
    );
}

/// Point `paths.worktree` at a cached checkout of `revision`; false means use the plain path.
pub(super) fn checkout(paths: &mut Paths, revision: &str) -> bool {
    if disabled() {
        return false;
    }
    let Some(base) = base() else {
        return false;
    };
    let entry = base.join(key(&paths.root, revision));
    let tree = entry.join("tree");
    let log = paths.directory.join("setup.log");
    if tree.exists() {
        if reusable(&tree, revision, &log) {
            // Evidence of a previous run must not be mistaken for this one's.
            let _ = fs::remove_dir_all(tree.join(".target/stress"));
            paths.worktree = tree;
            paths.cached = true;
            touch(&entry);
            println!("stress: reusing cached build {}", entry.display());
            return true;
        }
        eprintln!(
            "stress: discarding unusable cache entry {}",
            entry.display()
        );
        discard(paths, &entry);
    }
    let original = std::mem::replace(&mut paths.worktree, tree);
    let created = fs::create_dir_all(&entry).and_then(|()| revision::add(paths, revision));
    if let Err(error) = created {
        eprintln!("stress: build cache unavailable: {error}");
        paths.worktree = original;
        discard(paths, &entry);
        return false;
    }
    paths.cached = true;
    touch(&entry);
    true
}

fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_dir() {
        fs::read_dir(path)
            .map(|rd| rd.flatten().map(|e| size(&e.path())).sum())
            .unwrap_or(0)
    } else {
        meta.len()
    }
}

/// Evict the least recently used entries beyond the entry-count and size bounds; never `keep`.
pub(super) fn evict(paths: &Paths) {
    let Some(base) = base() else {
        return;
    };
    let keep = paths.worktree.parent().map(Path::to_path_buf);
    let cap = std::env::var("STILRA_STRESS_CACHE_GIB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(MAX_GIB)
        << 30;
    let Ok(listing) = fs::read_dir(&base) else {
        return;
    };
    let mut entries: Vec<(SystemTime, u64, PathBuf)> = listing
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .map(|p| {
            let used = fs::metadata(p.join("used"))
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (used, size(&p), p)
        })
        .collect();
    entries.sort();
    let mut total: u64 = entries.iter().map(|e| e.1).sum();
    let mut count = entries.len() as u64;
    for (_, bytes, path) in entries {
        if count <= MAX_ENTRIES && total <= cap {
            break;
        }
        if keep.as_deref() == Some(path.as_path()) {
            continue;
        }
        discard(paths, &path);
        count -= 1;
        total = total.saturating_sub(bytes);
    }
}
