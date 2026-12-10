//! Follow the compositor log of a private session, line by line, with a deadline.

use crate::common::Result;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(1);

/// Complete lines of an append-only log, from the start of the file.
pub struct LogTail {
    path: PathBuf,
    offset: u64,
    pending: Vec<u8>,
}

/// The compositor log under a session's `XDG_STATE_HOME`.
pub fn compositor_log(state_home: &str) -> PathBuf {
    Path::new(state_home).join("stilra/logs/wm.log")
}

impl LogTail {
    pub fn open(path: PathBuf) -> LogTail {
        LogTail {
            path,
            offset: 0,
            pending: Vec::new(),
        }
    }

    fn read_more(&mut self) -> Result<()> {
        let Ok(mut file) = File::open(&self.path) else {
            return Ok(());
        };

        file.seek(SeekFrom::Start(self.offset))
            .map_err(|e| e.to_string())?;
        let mut chunk = Vec::new();
        file.read_to_end(&mut chunk).map_err(|e| e.to_string())?;
        self.offset += chunk.len() as u64;
        self.pending.extend(chunk);

        Ok(())
    }

    /// Next complete line before `end`, without its newline.
    pub fn next_line(&mut self, end: Instant, what: &str) -> Result<Vec<u8>> {
        loop {
            if let Some(newline) = self.pending.iter().position(|byte| *byte == b'\n') {
                let mut line: Vec<u8> = self.pending.drain(..=newline).collect();
                line.pop();

                return Ok(line);
            }

            self.read_more()?;

            if self.pending.contains(&b'\n') {
                continue;
            }

            if Instant::now() >= end {
                return Err(format!("timed out waiting for {what}"));
            }

            sleep(POLL);
        }
    }

    /// Read until a line holds every `parts` string; return it.
    pub fn until(&mut self, parts: &[&str], timeout: Duration, what: &str) -> Result<Vec<u8>> {
        let end = Instant::now() + timeout;

        loop {
            let line = self.next_line(end, what)?;

            if parts.iter().all(|part| contains(&line, part.as_bytes())) {
                return Ok(line);
            }
        }
    }
}

pub fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn lines_arrive_whole_and_in_order() {
        let path = std::env::temp_dir().join(format!("logtail-{}", std::process::id()));
        let mut file = File::create(&path).unwrap();
        file.write_all(b"one\ntw").unwrap();
        let mut tail = LogTail::open(path.clone());
        let end = Instant::now() + Duration::from_millis(50);
        assert_eq!(tail.next_line(end, "one").unwrap(), b"one");
        assert!(tail.next_line(end, "two").is_err());
        file.write_all(b"o\nthree\n").unwrap();
        let line = tail
            .until(&["thr"], Duration::from_secs(1), "three")
            .unwrap();
        assert_eq!(line, b"three");
        let _ = std::fs::remove_file(path);
    }
}
