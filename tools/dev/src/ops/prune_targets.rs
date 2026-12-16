//! `prune-targets`: free the compiled output of idle worktrees (build units, deps, incremental).
//!
//! Deletes `<profile>/{build,deps,incremental,.fingerprint,examples}` and the executables of every
//! profile under a worktree's `.target` when the worktree saw no build or `git` activity for N hours.
//! Keeps `dev-env` (the Nix GC-root profile). Busy targets (a live Cargo lock) are skipped.
//! Also prunes the shared Mesa and fontconfig caches (see `prune_caches`).

use super::args::Args;
use super::prune_caches;
use crate::common::{Result, finish, git};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

const USAGE: &str = "usage: prune-targets [--hours N (default 24)] [--dry-run]";
const KEEP: [&str; 2] = [".cargo-lock", "CACHEDIR.TAG"];

/// Bytes of regular files below `path` (symlinks are not followed).
pub(super) fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };

    if !meta.is_dir() {
        return meta.len();
    }

    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| size(&entry.path())).sum())
        .unwrap_or(0)
}

/// Newest modification time of `path` and its entries down to `depth` levels.
pub(super) fn newest(path: &Path, depth: usize) -> SystemTime {
    let own = fs::symlink_metadata(path)
        .and_then(|meta| meta.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);

    if depth == 0 {
        return own;
    }

    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| newest(&entry.path(), depth - 1))
        .fold(own, SystemTime::max)
}

/// The worktree's `index`, whose mtime moves on checkout, commit and `git add`.
fn index_time(root: &Path) -> SystemTime {
    let git_dir = match fs::read_to_string(root.join(".git")) {
        Ok(text) => text
            .trim()
            .strip_prefix("gitdir:")
            .map(|dir| PathBuf::from(dir.trim())),
        Err(_) => Some(root.join(".git")),
    };

    git_dir
        .and_then(|dir| {
            fs::metadata(dir.join("index"))
                .and_then(|meta| meta.modified())
                .ok()
        })
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn profiles(target: &Path) -> Vec<PathBuf> {
    fs::read_dir(target)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.join("build").is_dir() || path.join("deps").is_dir())
        .collect()
}

/// True when another Cargo holds the profile's build lock.
fn busy(profile: &Path) -> bool {
    File::open(profile.join(".cargo-lock"))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(TryLockError::WouldBlock)))
}

/// Prune one worktree's `.target`: the bytes freed (or freeable), or why it was skipped.
pub(super) fn prune(
    root: &Path,
    idle: Duration,
    dry: bool,
) -> std::result::Result<u64, &'static str> {
    prune_with(root, idle, dry, busy)
}

/// [`prune`] with the busy probe injected, so tests need not race a real file lock.
pub(super) fn prune_with(
    root: &Path,
    idle: Duration,
    dry: bool,
    is_busy: impl Fn(&Path) -> bool,
) -> std::result::Result<u64, &'static str> {
    let target = root.join(".target");
    let profiles = profiles(&target);
    let active = profiles
        .iter()
        .map(|profile| newest(profile, 3))
        .fold(index_time(root), SystemTime::max);

    if profiles.is_empty() {
        return Err("no build output");
    }

    if profiles.iter().any(|profile| is_busy(profile)) {
        return Err("busy");
    }

    if SystemTime::now().duration_since(active).unwrap_or_default() < idle {
        return Err("recently active");
    }

    let mut freed = 0;

    for profile in profiles {
        for entry in fs::read_dir(&profile).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();

            if KEEP.iter().any(|keep| name == *keep) {
                continue;
            }

            freed += size(&path);

            if !dry {
                let _ = if path.is_dir() && !path.is_symlink() {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
            }
        }
    }

    Ok(freed)
}

fn worktrees() -> Result<Vec<PathBuf>> {
    let listing = git::output(&["worktree", "list", "--porcelain"])?;

    Ok(listing
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect())
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1u64 << 30) as f64)
}

fn command(args: &[String]) -> Result<()> {
    let args =
        Args::parse(args, &["--hours"], &["--dry-run"]).map_err(|e| format!("{e}\n{USAGE}"))?;
    let hours = args.number("--hours", 24)?;
    let idle = Duration::from_secs(hours as u64 * 3600);
    let dry = args.flag("--dry-run");
    let here = fs::canonicalize(".").unwrap_or_default();
    let mut total = 0;

    for root in worktrees()? {
        if fs::canonicalize(&root).is_ok_and(|root| root == here) {
            continue;
        }

        match prune(&root, idle, dry) {
            Ok(freed) => {
                total += freed;
                println!("{:>10}  {}", megabytes(freed), root.display());
            }
            Err(why) => println!("{:>10}  {} ({why})", "-", root.display()),
        }
    }

    if let Some(root) = prune_caches::root() {
        for (path, freed) in prune_caches::prune(&root, idle, dry) {
            total += freed;
            println!("{:>10}  {}", megabytes(freed), path.display());
        }
    }

    println!(
        "{} {}",
        megabytes(total),
        if dry { "would be freed" } else { "freed" }
    );

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(command(args))
}

#[cfg(test)]
#[path = "prune_targets_tests.rs"]
mod tests;
