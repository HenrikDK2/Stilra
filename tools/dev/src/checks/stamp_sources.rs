//! Make a restored Cargo target reusable: tracked files whose content is unchanged since the
//! manifest was written get an old modification time, so Cargo's mtime freshness test keeps their
//! artifacts, while every changed or new file keeps its checkout time and rebuilds.
//!
//!   stamp-sources [--manifest PATH]    (default `.target/.source-manifest`)
//!
//! The manifest lists `blob-id TAB path` per tracked file and is rewritten for the next run.

use crate::common::{Result, finish, git, repo};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, SystemTime};

const USAGE: &str = "usage: stilra-dev stamp-sources [--manifest PATH]";
const DEFAULT_MANIFEST: &str = ".target/.source-manifest";

/// `(blob id, path)` per tracked file from `git ls-files -s -z`.
fn tracked(listing: &[u8]) -> Vec<(String, String)> {
    String::from_utf8_lossy(listing)
        .split('\0')
        .filter_map(|entry| {
            let (meta, path) = entry.split_once('\t')?;
            let id = meta.split_whitespace().nth(1)?;

            Some((id.to_owned(), path.to_owned()))
        })
        .collect()
}

fn previous(text: &str) -> HashMap<&str, &str> {
    text.lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(id, path)| (path, id))
        .collect()
}

/// Set a regular file's modification time; symbolic links and unreadable paths are skipped.
fn age(path: &Path, when: SystemTime) -> bool {
    let regular = fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file());

    regular
        && OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(when))
            .is_ok()
}

fn stamp(root: &Path, manifest: &Path) -> Result<String> {
    let output = Command::new("git")
        .args(["ls-files", "-s", "-z"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git: {e}"))?;

    if !output.status.success() {
        return Err("git ls-files failed".into());
    }

    let files: Vec<_> = tracked(&output.stdout)
        .into_iter()
        .map(|(_, path)| path)
        .filter(|path| fs::symlink_metadata(root.join(path)).is_ok_and(|info| info.is_file()))
        .collect();
    let blobs = git::blob_ids(root, &files)?;
    let old = match fs::read_to_string(manifest) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{}: {error}", manifest.display())),
    };
    let known = previous(old.strip_prefix("working-files-v2\n").unwrap_or(""));

    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);
    let mut kept = 0;
    let mut text = String::from("working-files-v2\n");

    for (id, path) in blobs.iter().zip(&files) {
        if known.get(path.as_str()) == Some(&id.as_str()) && age(&root.join(path), when) {
            kept += 1;
        }

        let _ = writeln!(text, "{id}\t{path}");
    }

    if let Some(parent) = manifest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }

    crate::common::persist::write(manifest, text.as_bytes())
        .map_err(|e| format!("{}: {e}", manifest.display()))?;

    Ok(format!(
        "stamp-sources: {kept} of {} tracked files unchanged since the cached build",
        files.len()
    ))
}

fn go(args: &[String]) -> Result<()> {
    let mut manifest = PathBuf::from(DEFAULT_MANIFEST);
    let mut it = args.iter();

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--manifest" => manifest = it.next().ok_or(USAGE)?.into(),
            _ => return Err(USAGE.into()),
        }
    }

    let root = repo::root();
    let manifest = root.join(manifest);

    println!("{}", stamp(root, &manifest)?);

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(go(args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_and_manifest_round_trip() {
        let listing = b"100644 abc123 0\tsrc/a.rs\x00100755 def456 0\ttools/x y\0";
        let files = tracked(listing);

        assert_eq!(files[0], ("abc123".into(), "src/a.rs".into()));
        assert_eq!(files[1], ("def456".into(), "tools/x y".into()));

        let text = "abc123\tsrc/a.rs\n";

        assert_eq!(previous(text).get("src/a.rs"), Some(&"abc123"));
    }

    #[test]
    fn cached_index_bytes_cannot_age_an_unstaged_edit() {
        let temp = crate::common::testing::TempDir::new("stamp-working-bytes");
        let root = temp.path();
        let git = |args: &[&str]| {
            assert!(
                Command::new("git")
                    .current_dir(root)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        git(&["init", "-q"]);
        let edited = temp.write("edit.rs", "old");
        let control = temp.write("control.rs", "unmodified");
        git(&["add", "."]);

        let manifest = root.join("source-manifest");
        stamp(root, &manifest).unwrap();
        fs::write(&edited, "new").unwrap();
        stamp(root, &manifest).unwrap();
        let aged = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);
        assert_eq!(fs::metadata(control).unwrap().modified().unwrap(), aged);
        assert_ne!(fs::metadata(edited).unwrap().modified().unwrap(), aged);
    }

    #[test]
    fn unchanged_files_age_and_changed_files_stay_new() {
        let dir = std::env::temp_dir().join(format!("stamp-sources-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.rs");
        fs::write(&file, "x").unwrap();
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(86_400);

        assert!(age(&file, when));
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), when);
        assert!(!age(&dir.join("missing.rs"), when));
        fs::remove_dir_all(&dir).unwrap();
    }
}
