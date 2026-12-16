//! Shared host caches under `$XDG_CACHE_HOME/stilra` (Mesa shader caches, fontconfig caches).
//!
//! Each cache holds one directory per key, where the key hashes a store path (Mesa, fonts) and
//! the journey env code computes it. The key is not recomputed here (the library owns it and the
//! tool stays std-only), so instead the newest key directory is always kept, since the live key is
//! the one journeys touched last, and any other key used within the idle window is kept too.
//! Keys left behind by Mesa or font updates are deleted.

use super::prune_targets::{newest, size};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Shared caches with one directory per key.
const CACHES: [&str; 2] = ["mesa", "fontconfig"];

/// `$XDG_CACHE_HOME/stilra` (or `~/.cache/stilra`), the root of the shared caches.
pub(super) fn root() -> Option<PathBuf> {
    let absolute = |path: OsString| Some(PathBuf::from(path)).filter(|path| path.is_absolute());

    std::env::var_os("XDG_CACHE_HOME")
        .and_then(absolute)
        .or_else(|| {
            std::env::var_os("HOME")
                .and_then(absolute)
                .map(|home| home.join(".cache"))
        })
        .map(|cache| cache.join("stilra"))
}

/// Key directories of one cache, newest first.
fn keys(cache: &Path) -> Vec<(SystemTime, PathBuf)> {
    let mut keys: Vec<_> = fs::read_dir(cache)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && !path.is_symlink())
        .map(|path| (newest(&path, 2), path))
        .collect();

    keys.sort_by_key(|key| std::cmp::Reverse(key.0));
    keys
}

/// Prune the stale keys of every shared cache under `root`: the bytes freed per deleted key
/// directory. The newest key of each cache and keys used within `idle` are kept.
pub(super) fn prune(root: &Path, idle: Duration, dry: bool) -> Vec<(PathBuf, u64)> {
    let mut removed = Vec::new();

    for cache in CACHES {
        for (index, (used, path)) in keys(&root.join(cache)).into_iter().enumerate() {
            let recent = SystemTime::now().duration_since(used).unwrap_or_default() < idle;

            if index == 0 || recent {
                continue;
            }

            let freed = size(&path);

            if !dry {
                let _ = fs::remove_dir_all(&path);
            }

            removed.push((path, freed));
        }
    }

    removed
}

#[cfg(test)]
#[path = "prune_caches_tests.rs"]
mod tests;
