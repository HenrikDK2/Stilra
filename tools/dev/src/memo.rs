//! Content-keyed pass cache for the pure repository checks.
//!
//! The key hashes a schema version and every tracked or untracked-unignored file's content, so an
//! unchanged tree skips the check on any branch. A miss, an unreadable or corrupt entry, or any
//! error computing the key runs the check. Only a pass is stored. `STILRA_CHECK_CACHE=0` bypasses it.

use crate::common::process;
use crate::common::sha256::{Sha256, sha256};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::SystemTime;

/// Checks whose result depends only on repository file contents (given no arguments).
const PURE: &[&str] = &[
    "check-lines",
    "check-docs",
    "check-crates",
    "check-ellipsis",
    "check-dead-pub",
    "check-vclock",
    "check-unsettled",
    "check-desktop",
    "check-perf",
    "check-structure",
    "check-span-map",
    "check-ui-home",
];
/// Checks that print nothing on success: the dispatcher adds one `<name>: ok` line.
const SILENT: &[&str] = &[
    "check-ellipsis",
    "check-dead-pub",
    "check-vclock",
    "check-unsettled",
    "check-desktop",
    "check-perf",
    "check-structure",
    "check-span-map",
    "check-ui-home",
    "check-build-shape",
    "check-test-switches",
    "check-docs",
    "check-quality",
];
const MAX_ENTRIES: usize = 300;
/// Layout version of the key. The tool's own sources are tracked files and so already part of the
/// content digest: a check edit changes the key, while a rebuild of identical sources keeps it.
const SCHEMA: &str = "check-memo 2";

/// An entry this tool wrote: `<pure check name>-<32 lowercase hex>`.
fn entry_name(name: &str) -> bool {
    PURE.iter().any(|check| {
        name.strip_prefix(check)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|hex| {
                hex.len() == 32 && hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
            })
    })
}

pub fn directory() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("STILRA_CHECK_CACHE_DIR").filter(|v| !v.is_empty()) {
        // A fixed subdirectory: eviction never sees unrelated files of an override directory.
        return Some(Path::new(&dir).join("stilra-check-results"));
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

/// Content digest of the running binary. It is remembered next to the results under the binary's
/// path, size and modification time, so hashing the file happens once per build.
pub fn exe_digest(directory: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let exe = Path::new("/proc/self/exe");
    let meta = std::fs::metadata(exe).ok()?;
    let stamp = format!(
        "{}\n{}\n{}\n{}.{}\n",
        exe.display(),
        meta.len(),
        meta.ino(),
        meta.mtime(),
        meta.mtime_nsec()
    ) + &format!("{}.{}\n", meta.ctime(), meta.ctime_nsec());
    let path = std::fs::read_link(exe).ok()?;
    let name = sha256(path.as_os_str().as_encoded_bytes());
    let note = directory.join(format!("exe-{}", &name[..32]));
    if let Some(hex) = std::fs::read_to_string(&note)
        .ok()
        .and_then(|text| text.strip_prefix(&stamp).map(|hex| hex.trim().to_string()))
        .filter(|hex| hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Some(hex);
    }

    let hex = sha256(&std::fs::read(exe).ok()?);
    let _ = std::fs::create_dir_all(directory);
    let _ = crate::common::persist::write(&note, format!("{stamp}{hex}").as_bytes());
    Some(hex)
}

/// Hex digest over the tool binary and the repository content, or None when not computable.
fn key(check: &str) -> Option<String> {
    let mut digest = Sha256::default();
    digest.update(SCHEMA.as_bytes());
    digest.update(exe_digest(&directory()?)?.as_bytes());

    // Identical files can have a different thin-crate debt ceiling on another branch.
    if check == "check-crates" {
        for revision in crate::checks::thin_revisions().ok()? {
            digest.update(revision.as_bytes());
        }
    }

    // The three listings walk the tree independently: run them side by side.
    let (staged, modified, untracked) = std::thread::scope(|scope| {
        let staged = scope.spawn(|| git_list(&["ls-files", "-s", "-z"]));
        let modified = scope.spawn(|| git_list(&["ls-files", "-z", "-m"]));
        let untracked = git_list(&["ls-files", "-z", "-o", "--exclude-standard"]);
        (
            staged.join().ok().flatten(),
            modified.join().ok().flatten(),
            untracked,
        )
    });
    digest.update(&staged?);
    let dirty = [modified?, untracked?].concat();
    for name in dirty.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        let path = Path::new(std::str::from_utf8(name).ok()?);
        digest.update(name);
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_symlink() => {
                digest.update(b"\0link\0");
                digest.update(
                    std::fs::read_link(path)
                        .ok()?
                        .as_os_str()
                        .as_encoded_bytes(),
                );
            }
            Ok(meta) if meta.is_file() => {
                digest.update(b"\0file\0");
                digest.update(&std::fs::read(path).ok()?);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                digest.update(b"\0absent")
            }
            _ => return None,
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
        .filter(|e| {
            // `DirEntry::file_type` does not follow symlinks: only plain files of our own names.
            e.file_type().is_ok_and(|t| t.is_file()) && entry_name(&e.file_name().to_string_lossy())
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    entries.sort_unstable();
    let excess = entries.len().saturating_sub(MAX_ENTRIES);
    for (_, old) in entries.into_iter().take(excess) {
        let _ = std::fs::remove_file(old);
    }
}

fn ran(name: &str, args: &[String], check: fn(&[String]) -> ExitCode) -> ExitCode {
    let code = check(args);

    if code == ExitCode::SUCCESS && args.is_empty() && SILENT.contains(&name) {
        println!("{name}: ok");
    }

    code
}

/// Run `check`, skipping it when the same content already passed.
pub fn run(name: &str, args: &[String], check: fn(&[String]) -> ExitCode) -> ExitCode {
    // The index records a gitlink even when its working tree is absent or dirty.
    let bypass = std::env::var("STILRA_CHECK_CACHE").is_ok_and(|v| v == "0")
        || (name == "check-docs" && Path::new(".gitmodules").exists());
    let (Some(directory), true) = (
        directory(),
        args.is_empty() && !bypass && PURE.contains(&name),
    ) else {
        return ran(name, args, check);
    };

    let Some(before) = key(name) else {
        return ran(name, args, check);
    };
    let entry = directory.join(format!("{name}-{}", &before[..32]));

    // The entry stores its own key: a truncated or damaged file never counts as a pass.
    if std::fs::read_to_string(&entry).is_ok_and(|text| text == before) {
        println!("{name}: unchanged since last pass (cached; STILRA_CHECK_CACHE=0 reruns)");
        return ExitCode::SUCCESS;
    }

    let code = ran(name, args, check);
    if code == ExitCode::SUCCESS && key(name).as_deref() == Some(&before) {
        store(&directory, &entry, &before);
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_only_matches_own_entry_names() {
        let hex = "0123456789abcdef".repeat(2);
        assert!(entry_name(&format!("check-lines-{hex}")));
        assert!(entry_name(&format!("check-docs-{hex}")));
        for bad in [
            "check-lines-".to_string(),
            format!("check-lines-{}", &hex[1..]),
            format!("check-lines-{}", hex.to_uppercase()),
            format!("check-lines-{hex}.partial"),
            format!("other-{hex}"),
            "important.txt".to_string(),
        ] {
            assert!(!entry_name(&bad), "{bad}");
        }
    }
}
