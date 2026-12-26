//! One log file per run under `target/run-logs/`, the newest thirty kept.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 30;
pub const SUMMARY_BYTES: usize = 6000;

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
        if path.extension().is_some_and(|e| e == "log") && path.symlink_metadata()?.is_file() {
            logs.push(path);
        }
    }
    logs.sort_unstable();
    let mut kept = 0;
    for old in logs.iter().rev() {
        let file = File::open(old)?;
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => continue,
            Err(TryLockError::Error(error)) => return Err(error),
            Ok(()) if kept < KEEP => kept += 1,
            Ok(()) => std::fs::remove_file(old)?,
        }
    }
    Ok(())
}

/// A new log file and its path relative to `cwd`.
pub fn create(cwd: &Path) -> io::Result<(File, PathBuf)> {
    let root = base(cwd);
    let dir = root.join("target/run-logs");
    std::fs::create_dir_all(&dir)?;
    // Serialize pruning and publication so no pruner sees an unlocked new log.
    let lifecycle = lockfile(&dir.join(".lifecycle"))?;
    lifecycle.lock()?;
    // Keep the logs out of git even where `target/` is not ignored.
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(&ignore, "*\n")?;
    }
    prune(&dir)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = dir.join(format!("{nanos}-{}.log", std::process::id()));
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    file.lock()?;
    let shown = path.strip_prefix(cwd).map(Path::to_path_buf);
    Ok((file, shown.unwrap_or(path)))
}

fn lockfile(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

/// Clip at a UTF-8 boundary. The original bytes always remain in the log.
pub fn clip(text: &str, bytes: usize) -> String {
    if text.len() <= bytes {
        return text.to_owned();
    }

    let end = text.floor_char_boundary(bytes.saturating_sub('…'.len_utf8()));
    format!("{}…", &text[..end])
}

/// Scan complete log lines while storing at most one summary-sized prefix per line.
pub fn lines(mut reader: impl BufRead, mut visit: impl FnMut(&str)) -> io::Result<()> {
    let mut line = Vec::new();
    let mut clipped = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            if !line.is_empty() {
                visit_line(&line, clipped, &mut visit);
            }

            return Ok(());
        }

        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let length = newline.unwrap_or(chunk.len());
        let keep = length.min(SUMMARY_BYTES.saturating_sub(line.len()));
        line.extend_from_slice(&chunk[..keep]);
        clipped |= keep < length;
        reader.consume(length + usize::from(newline.is_some()));
        if newline.is_some() {
            visit_line(&line, clipped, &mut visit);
            line.clear();
            clipped = false;
        }
    }
}

fn visit_line(line: &[u8], clipped: bool, visit: &mut impl FnMut(&str)) {
    let text = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line));
    if clipped || text.len() > SUMMARY_BYTES {
        let end = text.floor_char_boundary((SUMMARY_BYTES - '…'.len_utf8()).min(text.len()));
        visit(&format!("{}…", &text[..end]));
    } else {
        visit(&text);
    }
}
