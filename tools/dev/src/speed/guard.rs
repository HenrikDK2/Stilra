//! Restore guards for the harness's temporary edits. Both restore on drop, so a panic unwinds
//! cleanly; `recover` also puts back a file left edited by a run that was killed by a signal.

use crate::common::repo;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const BACKUPS: &str = ".target/speed/backup";

fn backup_path(path: &Path) -> PathBuf {
    let name = path.to_string_lossy().replace('/', "%");

    repo::root().join(BACKUPS).join(name)
}

/// A source file with a harmless comment appended; the original bytes return on drop.
pub struct EditGuard {
    path: PathBuf,
    original: Vec<u8>,
}

impl EditGuard {
    pub fn append_comment(path: &Path) -> Result<EditGuard, String> {
        let original = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let backup = backup_path(path);
        let io = |e: std::io::Error| format!("{}: {e}", path.display());

        std::fs::create_dir_all(backup.parent().unwrap_or(Path::new("."))).map_err(io)?;
        std::fs::write(&backup, &original).map_err(io)?;
        let mut edited = original.clone();
        edited.extend_from_slice(b"\n// stilra-dev speed: temporary comment\n");
        std::fs::write(path, edited).map_err(io)?;

        Ok(EditGuard {
            path: path.to_path_buf(),
            original,
        })
    }
}

impl Drop for EditGuard {
    fn drop(&mut self) {
        if std::fs::write(&self.path, &self.original).is_ok() {
            let _ = std::fs::remove_file(backup_path(&self.path));
        }
    }
}

/// Put back every file a killed run left edited (backups hold the original bytes).
pub fn recover() {
    let Ok(entries) = std::fs::read_dir(repo::root().join(BACKUPS)) else {
        return;
    };

    for entry in entries.flatten() {
        let original = entry.file_name().to_string_lossy().replace('%', "/");

        if std::fs::copy(entry.path(), &original).is_ok() {
            let _ = std::fs::remove_file(entry.path());
            eprintln!("speed: restored {original} from an interrupted run");
        }
    }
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
