//! One log file per run under `target/run-logs/`, the newest thirty kept.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 30;

/// The repository holding `from`, else `from` itself.
fn base(from: &Path) -> &Path {
    from.ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(from)
}

/// Delete all but the newest logs. Names start with the time, so name order is age order.
fn prune(dir: &Path) -> io::Result<()> {
    let mut logs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "log") {
            logs.push(path);
        }
    }
    logs.sort_unstable();
    for old in logs.iter().rev().skip(KEEP) {
        match std::fs::remove_file(old) {
            // Another run may prune at the same time.
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// A new log file and its path relative to `cwd`.
pub fn create(cwd: &Path) -> io::Result<(File, PathBuf)> {
    let root = base(cwd);
    let dir = root.join("target/run-logs");
    std::fs::create_dir_all(&dir)?;
    // Keep the logs out of git even where `target/` is not ignored.
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "*\n")?;
    }
    prune(&dir)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_millis();
    let path = dir.join(format!("{millis}-{}.log", std::process::id()));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let shown = path.strip_prefix(cwd).map(Path::to_path_buf);
    Ok((file, shown.unwrap_or(path)))
}
