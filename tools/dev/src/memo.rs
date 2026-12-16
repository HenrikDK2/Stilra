//! Content-keyed pass cache for the pure repository checks.
//!
//! The key hashes the tool binary and every tracked or untracked-unignored file's content, so an
//! unchanged tree skips the check on any branch. A miss, an unreadable or corrupt entry, or any
//! error computing the key runs the check. Only a pass is stored. `STILRA_CHECK_CACHE=0` bypasses it.

use crate::common::process;
use crate::common::sha256::Sha256;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

/// Checks whose result depends only on repository file contents (given no arguments).
const PURE: &[&str] = &[
    "check-lines",
    "check-docs",
    "check-crates",
    "check-ellipsis",
    "check-vclock",
    "check-ui-home",
];
const MAX_ENTRIES: usize = 300;

fn directory() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("STILRA_CHECK_CACHE_DIR").filter(|v| !v.is_empty()) {
        return Some(dir.into());
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".cache")))?;
    Some(cache.join("stilra/check-results"))
}

fn git_list(args: &[&str]) -> Option<Vec<u8>> {
    process::stdout("git", args).ok()
}

/// Hex digest over the tool binary and the repository content, or None when not computable.
fn key() -> Option<String> {
    let mut digest = Sha256::default();
    digest.update(&std::fs::read(std::env::current_exe().ok()?).ok()?);
    digest.update(&git_list(&["ls-files", "-s", "-z"])?);
    let dirty = git_list(&["ls-files", "-z", "-m", "-o", "--exclude-standard"])?;
    for name in dirty.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let path = Path::new(std::str::from_utf8(name).ok()?);
        digest.update(name);
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_symlink() => {
                digest.update(
                    std::fs::read_link(path)
                        .ok()?
                        .as_os_str()
                        .as_encoded_bytes(),
                );
            }
            Ok(meta) if meta.is_file() => digest.update(&std::fs::read(path).ok()?),
            _ => digest.update(b"\0absent"),
        }
        digest.update(&[0]);
    }
    Some(digest.hex())
}

fn store(directory: &Path, entry: &Path, key: &str) {
    let _ = std::fs::create_dir_all(directory);
    let partial = entry.with_extension("partial");
    if std::fs::write(&partial, key).is_ok() {
        let _ = std::fs::rename(&partial, entry);
    }
    let Ok(listing) = std::fs::read_dir(directory) else {
        return;
    };
    let mut entries: Vec<(SystemTime, PathBuf)> = listing
        .flatten()
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    entries.sort();
    let excess = entries.len().saturating_sub(MAX_ENTRIES);
    for (_, old) in entries.into_iter().take(excess) {
        let _ = std::fs::remove_file(old);
    }
}

/// Run `check`, skipping it when the same content already passed.
pub fn run(name: &str, args: &[String], check: fn(&[String]) -> ExitCode) -> ExitCode {
    let bypass = std::env::var("STILRA_CHECK_CACHE").is_ok_and(|v| v == "0");
    let (Some(directory), true) = (
        directory(),
        args.is_empty() && !bypass && PURE.contains(&name),
    ) else {
        return check(args);
    };
    let Some(before) = key() else {
        return check(args);
    };
    let entry = directory.join(format!("{name}-{}", &before[..32]));

    // The entry stores its own key: a truncated or damaged file never counts as a pass.
    if std::fs::read_to_string(&entry).is_ok_and(|text| text == before) {
        println!("{name}: unchanged since last pass (cached; STILRA_CHECK_CACHE=0 reruns)");
        return ExitCode::SUCCESS;
    }

    let code = check(args);
    if code == ExitCode::SUCCESS && key().as_deref() == Some(&before) {
        store(&directory, &entry, &before);
    }
    code
}
