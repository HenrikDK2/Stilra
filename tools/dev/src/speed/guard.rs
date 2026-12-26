//! Temporary edits in the private speed-measurement snapshot.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub fn append_comment(root: &Path, relative: &str) -> Result<(), String> {
    let path = root.join(relative);
    let error = |e: std::io::Error| format!("{}: {e}", path.display());
    let real = path.canonicalize().map_err(error)?;
    if !real.starts_with(root) || !std::fs::symlink_metadata(&path).map_err(error)?.is_file() {
        return Err(format!(
            "{}: expected a regular source in the snapshot",
            path.display()
        ));
    }

    OpenOptions::new()
        .append(true)
        .open(real)
        .and_then(|mut file| file.write_all(b"\n// stilra-dev speed: temporary comment\n"))
        .map_err(error)
}

/// Git files the commit-identity build script watches, with their modification times set to now;
/// the original times return on drop.
pub struct TouchGuard {
    saved: Vec<(PathBuf, SystemTime)>,
}

impl TouchGuard {
    pub fn touch(paths: &[PathBuf]) -> Result<TouchGuard, String> {
        let mut guard = TouchGuard { saved: Vec::new() };

        for path in paths {
            let io = |e: std::io::Error| format!("{}: {e}", path.display());
            let before = std::fs::metadata(path)
                .and_then(|m| m.modified())
                .map_err(io)?;

            set_modified(path, SystemTime::now()).map_err(io)?;
            guard.saved.push((path.clone(), before));
        }

        Ok(guard)
    }
}

impl Drop for TouchGuard {
    fn drop(&mut self) {
        for (path, time) in &self.saved {
            let _ = set_modified(path, *time);
        }
    }
}

fn set_modified(path: &Path, time: SystemTime) -> std::io::Result<()> {
    let file: File = OpenOptions::new().write(true).open(path)?;

    file.set_modified(time)
}
