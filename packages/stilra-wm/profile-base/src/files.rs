//! The capture directory's files: JSON rows, private atomic writes and recorder sidecars.

use crate::json::{self, Style, Value};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use stilra_os_api::programs::is_known;

/// The JSON value on each non-blank line of a file.
pub fn jsonl(path: &Path) -> io::Result<Vec<Value>> {
    Ok(json::parse_lines(
        &fs::read(path).map_err(|error| crate::host::os_error(error, path))?,
    )?)
}

/// Read and parse one JSON file.
pub fn read_json(path: &Path) -> io::Result<Value> {
    Ok(json::parse(
        &fs::read(path).map_err(|error| crate::host::os_error(error, path))?,
    )?)
}

/// Write `name` in `directory` through an exclusive 0600 temporary file and rename
/// (never follows a symlink at the temp path; report reruns can overlap).
pub fn atomic(directory: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    crate::host::validate_name(name, "file name")?;
    stilra_os_api::AtomicWrite::private(directory.join(name)).write(contents)
}

/// `json.dumps(value, indent=2) + "\n"`.
pub fn pretty(value: &Value) -> Vec<u8> {
    let mut text = json::dumps(value, Style::Indent);
    text.push('\n');

    text.into_bytes()
}

/// A Nix executable keeps its leading dot in recorder filenames. Accept only
/// wrapped binaries known to the session report and a canonical nonzero PID.
pub fn selected(name: &str, suffix: &str) -> bool {
    let Some(stem) = name.strip_suffix(suffix) else {
        return false;
    };
    let Some(hidden) = stem.strip_prefix('.') else {
        return !stem.is_empty();
    };
    if !matches!(suffix, ".heap.json" | ".wakeups.json" | ".trace.json") {
        return false;
    }
    let Some((binary, pid)) = hidden.rsplit_once("-wrapped-") else {
        return false;
    };
    !pid.starts_with(['0', '+']) && pid.parse::<u32>().is_ok() && is_known(binary)
}

/// Regular sidecars in filename order.
pub fn glob(directory: &Path, suffix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| selected(name, suffix))
                && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable();

    paths
}

#[cfg(test)]
mod security_tests {
    #![allow(
        clippy::unwrap_used,
        clippy::let_underscore_must_use,
        reason = "tests assert via unwrap and clean up fixtures"
    )]

    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn atomic_uses_private_mode_rejects_traversal_and_never_clobbers_symlink_target() {
        let root =
            std::env::temp_dir().join(format!("stilra-profile-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        crate::host::create_private_dir(&root).unwrap();

        for bad in ["", ".", "..", "../escape", "sub/file", "a..b"] {
            assert!(
                atomic(&root, bad, b"x").is_err(),
                "file name {bad:?} must be rejected"
            );
        }

        // Pre-plant symlinks at both the old predictable temp name and the target path:
        // AtomicWrite::private must never follow either symlink into `victim`.
        let victim = root.join("victim");
        fs::write(&victim, b"untouched").unwrap();
        symlink(&victim, root.join(format!(".tmp{}-0", std::process::id()))).unwrap();
        symlink(&victim, root.join("report.json")).unwrap();

        atomic(&root, "report.json", b"{}").unwrap();
        assert_eq!(fs::read(&victim).unwrap(), b"untouched");
        let target = root.join("report.json");
        assert_eq!(fs::read(&target).unwrap(), b"{}");
        assert_eq!(
            fs::symlink_metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod sidecar_tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;
    use stilra_os_files::file_tree::Stage;

    #[test]
    fn hidden_sidecars_require_a_known_binary_and_canonical_pid() {
        for name in [
            ".stilra-notify-wrapped-130487.wakeups.json",
            ".stilra-files-wrapped-136144.wakeups.json",
            ".panel-wrapped-1.wakeups.json",
            "wallpaper.wakeups.json",
        ] {
            assert!(selected(name, ".wakeups.json"), "{name}");
        }
        assert!(selected(".panel-wrapped-12.trace.json", ".trace.json"));
        assert!(!selected(
            ".panel-wrapped-12.evidence.json",
            ".evidence.json"
        ));
        for name in [
            ".heap.json",
            ".private.heap.json",
            ".private-wrapped-1.heap.json",
            ".stilra-panel-1.heap.json",
            "..panel-wrapped-1.heap.json",
            ".panel-wrapped-1.heap.json.part",
            ".panel-wrapped-1.partial.heap.json",
            ".panel-wrapped-0.heap.json",
            ".panel-wrapped-01.heap.json",
            ".panel-wrapped-+1.heap.json",
            ".panel-wrapped-4294967296.heap.json",
        ] {
            assert!(!selected(name, ".heap.json"), "{name}");
        }
    }

    #[test]
    fn wrapped_symlinks_are_excluded() {
        let dir = Stage::with_prefix(&std::env::temp_dir(), ".profile-links-").unwrap();
        let file = dir.path().join("private");
        fs::write(&file, "{}").unwrap();
        std::os::unix::fs::symlink(&file, dir.path().join(".panel-wrapped-5.trace.json")).unwrap();
        assert!(glob(dir.path(), ".trace.json").is_empty());
    }
}
