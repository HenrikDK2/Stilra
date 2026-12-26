//! Reusable build worktrees keyed by base commit (or lane name) and build environment.
//!
//! Entries are standalone repositories (borrowing the caller's objects), never registered worktrees
//! of the caller's repository.
//!
//! A repeat run against the same base reuses the entry's `.target`, so Cargo finds the build up
//! to date. A lane (`--lane NAME`) is keyed by name instead: the next commit is checked out in the
//! same worktree and only changed crates rebuild. Any problem with an entry falls back to a fresh, uncached worktree.

use super::{command, paths::Paths, revision};
use crate::common::sha256::Sha256;
use crate::lane::Lease;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// The last two references stay built; older entries are evicted.
const MAX_ENTRIES: u64 = 2;
const MAX_GIB: u64 = 40;
const SUBDIRECTORY: &str = "stilra-stress-build";

/// `STILRA_STRESS_CACHE=0` bypasses the cache (also `STILRA_STRESS_CACHE_DIR` and `_GIB` tune it).
pub(super) fn disabled() -> bool {
    std::env::var("STILRA_STRESS_CACHE").is_ok_and(|v| v == "0")
}

pub(super) fn base(root: &Path) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("STILRA_STRESS_CACHE_DIR").filter(|v| !v.is_empty()) {
        // A fixed subdirectory: eviction never sees unrelated files of an override directory.
        return Some(Path::new(&dir).join(SUBDIRECTORY));
    }
    // Inside the checkout's ignored `.target`: bounded, and gone with the container.
    Some(root.join(".target").join(SUBDIRECTORY))
}

/// The commit pins sources and `flake.lock`; the rest changes the binary without changing the commit.
fn key(root: &Path, revision: &str) -> String {
    // `revision` is a commit, or `lane:NAME`, which never changes with the commit.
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
        "stress-build-v2",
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

/// The entry's own `.target` must be a real directory that the commit does not track.
fn target_ok(tree: &Path, log: &Path) -> bool {
    fs::symlink_metadata(tree.join(".target")).is_ok_and(|meta| meta.is_dir())
        && command::git(tree, &["ls-files", "--", ".target"], log).is_ok_and(|l| l.is_empty())
}

/// A cache entry directory name: exactly the 32 lowercase hex digits of `key`.
fn entry_name(name: &str) -> bool {
    name.len() == 32 && name.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn reusable(tree: &Path, revision: &str, log: &Path) -> bool {
    tree.join(".git").exists()
        && target_ok(tree, log)
        && command::git(tree, &["rev-parse", "HEAD"], log).is_ok_and(|head| head == revision)
        && command::git(
            tree,
            &["status", "--porcelain", "--untracked-files=normal"],
            log,
        )
        .is_ok_and(|status| status.is_empty())
}

fn discard(entry: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(entry) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn entry_lock(entry: &Path) -> std::io::Result<Option<Lease>> {
    let parent = entry
        .parent()
        .ok_or_else(|| std::io::Error::other("cache entry has no parent"))?;
    let name = entry
        .file_name()
        .ok_or_else(|| std::io::Error::other("cache entry has no name"))?;
    Lease::attempt(&parent.join("locks").join(name))
}

/// Hold the cache lease until the caller has preserved its captures.
pub(super) fn checkout(
    paths: &mut Paths,
    revision: &str,
    lane: Option<&str>,
) -> std::io::Result<Option<Lease>> {
    if disabled() {
        return Ok(None);
    }
    let Some(base) = base(&paths.root) else {
        return Ok(None);
    };
    let entry = base.join(key(
        &paths.root,
        &lane.map_or_else(|| revision.to_owned(), |name| format!("lane:{name}")),
    ));
    let Some(lease) = entry_lock(&entry)? else {
        eprintln!(
            "stress: build cache {} is busy; using a private worktree",
            entry.display()
        );
        return Ok(None);
    };

    let tree = entry.join("tree");
    let log = paths.directory.join("setup.log");
    if let Ok(entry_meta) = fs::symlink_metadata(&entry) {
        let plain_tree = entry_meta.is_dir()
            && fs::symlink_metadata(&tree).is_ok_and(|meta| meta.is_dir())
            && fs::symlink_metadata(tree.join(".git")).is_ok_and(|meta| meta.is_dir());
        if plain_tree && lane.is_some() {
            // Move the lane to the new commit; ignored `.target` keeps its incremental state.
            let moved = command::git(
                &tree,
                &["checkout", "--quiet", "--force", "--detach", revision],
                &log,
            )
            .and_then(|_| command::git(&tree, &["clean", "-fdq"], &log));
            if moved.is_err() {
                eprintln!("stress: lane checkout failed: {moved:?}");
            }
        }

        if plain_tree && reusable(&tree, revision, &log) {
            // Evidence of a previous run must not be mistaken for this one's.
            discard(&tree.join(".target/stress"))?;
            paths.worktree = tree;
            paths.cached = true;
            paths.reused = true;
            touch(&entry);
            println!(
                "stress: reusing cached build {} at {}",
                entry.display(),
                &revision[..12]
            );
            return Ok(Some(lease));
        }
        eprintln!(
            "stress: discarding unusable cache entry {}",
            entry.display()
        );
        discard(&entry)?;
    }
    let original = std::mem::replace(&mut paths.worktree, tree);
    let created =
        fs::create_dir_all(&entry).and_then(|()| revision::add_standalone(paths, revision));
    if let Err(error) = created {
        eprintln!("stress: build cache unavailable: {error}");
        paths.worktree = original;
        discard(&entry)?;
        return Ok(None);
    }
    paths.cached = true;
    touch(&entry);
    Ok(Some(lease))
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
    let Some(base) = base(&paths.root) else {
        return;
    };
    let cap = std::env::var("STILRA_STRESS_CACHE_GIB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(MAX_GIB)
        << 30;
    evict_entries(&base, paths.worktree.parent(), cap);
}

fn evict_entries(base: &Path, keep: Option<&Path>, cap: u64) {
    let Ok(listing) = fs::read_dir(base) else {
        return;
    };
    let mut entries: Vec<(SystemTime, u64, PathBuf)> = listing
        .flatten()
        .filter(|e| {
            // `DirEntry::file_type` does not follow symlinks.
            e.file_type().is_ok_and(|t| t.is_dir()) && entry_name(&e.file_name().to_string_lossy())
        })
        .map(|e| e.path())
        .map(|p| {
            let used = fs::metadata(p.join("used"))
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (used, size(&p), p)
        })
        .collect();
    entries.sort_unstable();
    let mut total: u64 = entries.iter().map(|e| e.1).sum();
    let mut count = entries.len() as u64;
    for (_, bytes, path) in entries {
        if count <= MAX_ENTRIES && total <= cap {
            break;
        }
        if keep == Some(path.as_path()) {
            continue;
        }

        let lease = match entry_lock(&path) {
            Ok(Some(lease)) => lease,
            Ok(None) => continue,
            Err(error) => {
                eprintln!(
                    "stress: cannot lock {} for eviction: {error}",
                    path.display()
                );
                continue;
            }
        };

        if let Err(error) = discard(&path) {
            eprintln!("stress: cannot evict {}: {error}", path.display());
            continue;
        }

        drop(lease);
        count -= 1;
        total = total.saturating_sub(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_preserves_an_active_entry_until_its_lease_is_released() {
        let base = crate::fixture_io::Scratch::new("stress-cache-eviction").unwrap();
        let active = base.path().join("a".repeat(32));
        let idle = base.path().join("b".repeat(32));
        let keep = base.path().join("c".repeat(32));
        for path in [&active, &idle, &keep] {
            fs::create_dir(path).unwrap();
            fs::write(path.join("capture"), "workload evidence").unwrap();
        }

        let lease = entry_lock(&active).unwrap().unwrap();
        evict_entries(base.path(), Some(&keep), 0);
        assert_eq!(
            fs::read_to_string(active.join("capture")).unwrap(),
            "workload evidence"
        );
        assert!(!idle.exists());
        assert!(keep.is_dir());
        drop(lease);
        evict_entries(base.path(), Some(&keep), 0);
        assert!(!active.exists());
        assert!(keep.is_dir());
    }

    #[test]
    fn entry_names_and_targets_are_validated() {
        assert!(entry_name(&"a0".repeat(16)));
        for bad in ["", "tree", &"A0".repeat(16), &"a0".repeat(17)] {
            assert!(!entry_name(bad));
        }
        let dir = std::env::temp_dir().join(format!("stilra-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("real")).unwrap();
        let log = dir.join("log");
        command::git(&dir, &["init", "-q", "real"], &log).unwrap();
        let tree = dir.join("real");
        assert!(!target_ok(&tree, &log), "missing .target is not reusable");
        fs::create_dir(tree.join(".target")).unwrap();
        assert!(target_ok(&tree, &log));
        fs::remove_dir(tree.join(".target")).unwrap();
        std::os::unix::fs::symlink("/", tree.join(".target")).unwrap();
        assert!(!target_ok(&tree, &log), "symlink .target is rejected");
        fs::remove_file(tree.join(".target")).unwrap();
        fs::create_dir(tree.join(".target")).unwrap();
        fs::write(tree.join(".target/x"), "x").unwrap();
        command::git(&tree, &["add", "-f", ".target/x"], &log).unwrap();
        assert!(!target_ok(&tree, &log), "tracked .target is rejected");
        let _ = fs::remove_dir_all(&dir);
    }
}
