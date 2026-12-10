//! Scratch directories and regex line waits shared by the capture and screenshot benchmarks
//! (ports of flow_session.scratch, session_io.line and directory_events.py).

use crate::common::Result;
use crate::common::rx::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, BufRead};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A temporary directory removed on drop.
pub struct Scratch {
    path: PathBuf,
}

impl Scratch {
    pub fn new(prefix: &str) -> io::Result<Scratch> {
        let nanos = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!("{prefix}{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path)?;

        Ok(Scratch { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Read lines until one matches `pattern`; the error carries the last lines read.
pub fn wait_match(stream: &mut impl BufRead, pattern: &Regex) -> Result<String> {
    let mut tail: Vec<String> = Vec::new();
    let mut raw = Vec::new();

    loop {
        raw.clear();

        if stream
            .read_until(b'\n', &mut raw)
            .map_err(|e| e.to_string())?
            == 0
        {
            return Err(format!(
                "EOF waiting for {:?}\n{}",
                pattern.as_str(),
                tail.join("")
            ));
        }

        let text = String::from_utf8_lossy(&raw).into_owned();

        if pattern.is_match(text.trim_end_matches('\n')) {
            return Ok(text);
        }

        tail.push(text);

        if tail.len() > 48 {
            tail.remove(0);
        }
    }
}

/// Names of finished files in `folder` that end in `suffix`; hidden temporary names are skipped.
pub fn finished_names(folder: &Path, suffix: &str) -> BTreeSet<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();

    entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(suffix) && !name.starts_with('.'))
        .collect()
}

/// Poll `folder` (std has no inotify) until a name ending in `suffix` that is not in `seen`
/// appears.
pub fn wait_new_name(
    folder: &Path,
    suffix: &str,
    seen: &BTreeSet<String>,
    timeout: Duration,
) -> Result<String> {
    let deadline = Instant::now() + timeout;

    loop {
        if let Some(name) = finished_names(folder, suffix).difference(seen).next() {
            return Ok(name.clone());
        }

        if Instant::now() > deadline {
            return Err(format!("no new {suffix} file in {}", folder.display()));
        }

        std::thread::sleep(Duration::from_micros(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::rx::re;

    #[test]
    fn wait_match_ignores_the_line_break_for_anchors() {
        let mut input = io::Cursor::new(b"noise\nshown\nlater\n".to_vec());

        assert_eq!(wait_match(&mut input, re("^shown$")).unwrap(), "shown\n");
        assert!(wait_match(&mut input, re("^shown$")).is_err());
    }

    #[test]
    fn new_names_skip_hidden_temporaries_and_known_files() {
        let scratch = Scratch::new("fixture-io-test-").unwrap();
        fs::write(scratch.path().join("old.png"), b"").unwrap();
        let seen = finished_names(scratch.path(), ".png");
        fs::write(scratch.path().join(".new.png"), b"").unwrap();
        fs::write(scratch.path().join("new.png"), b"").unwrap();

        let name = wait_new_name(scratch.path(), ".png", &seen, Duration::from_secs(2));

        assert_eq!(name.unwrap(), "new.png");
    }
}
