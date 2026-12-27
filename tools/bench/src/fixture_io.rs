//! Scratch directories and regex line waits shared by the capture and screenshot benchmarks
//! (ports of flow_session.scratch, session_io.line and directory_events.py).

use crate::common::Result;
use crate::common::rx::Regex;
use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::Child;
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

/// Poll an owned child's regular output file, so a silent child or a partial line
/// cannot keep startup waiting on a pipe. The caller retains the child on every error.
pub fn wait_match(
    path: &Path,
    child: &mut Child,
    pattern: &Regex,
    timeout: Duration,
) -> Result<String> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Err(format!(
                "child exited {status} waiting for {}",
                pattern.as_str()
            ));
        }

        let mut bytes = Vec::new();
        fs::File::open(path)
            .and_then(|file| file.take(65_537).read_to_end(&mut bytes))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if bytes.len() > 65_536 {
            return Err(format!(
                "{}: fixture readiness output exceeds 65536 bytes",
                path.display()
            ));
        }

        let text = String::from_utf8_lossy(&bytes);
        if let Some(line) = text
            .split_inclusive('\n')
            .filter_map(|line| line.strip_suffix('\n'))
            .find(|line| pattern.is_match(line))
        {
            return Ok(line.to_owned());
        }

        if Instant::now() >= deadline {
            return Err(format!(
                "timed out waiting for {} in {}",
                pattern.as_str(),
                path.display()
            ));
        }

        std::thread::sleep(Duration::from_millis(5));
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
    fn readiness_requires_a_complete_line_and_has_a_deadline() {
        let scratch = Scratch::new("fixture-readiness").unwrap();
        let log = scratch.path().join("stdout");
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        fs::write(&log, "noise\nshown").unwrap();
        let incomplete = wait_match(&log, &mut child, re("^shown$"), Duration::ZERO);
        fs::write(&log, "noise\nshown\nlater\n").unwrap();
        let ready = wait_match(&log, &mut child, re("^shown$"), Duration::ZERO);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(incomplete.unwrap_err().contains("timed out"));
        assert_eq!(ready.unwrap(), "shown");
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
