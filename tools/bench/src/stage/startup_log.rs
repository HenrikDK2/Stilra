//! Follow the compositor's private log to time the first surface of a launch.

use crate::common::Result;
use regex_lite::Regex;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

const TAIL_POLL: Duration = Duration::from_micros(200);

/// Time budget of one sample; reads inside it have their own shorter timeouts.
pub struct Deadline {
    end: Instant,
    label: String,
}

impl Deadline {
    pub fn new(seconds: Duration, label: &str) -> Deadline {
        Deadline {
            end: Instant::now() + seconds,
            label: label.to_owned(),
        }
    }

    pub fn check(&self) -> Result<()> {
        if Instant::now() > self.end {
            return Err(format!("{} stalled", self.label));
        }

        Ok(())
    }
}

/// Complete lines appended to a private log, read from the start.
pub struct LogTail {
    path: PathBuf,
    offset: u64,
    pending: Vec<u8>,
}

impl LogTail {
    pub fn new(path: PathBuf) -> LogTail {
        LogTail {
            path,
            offset: 0,
            pending: Vec::new(),
        }
    }

    pub fn next(&mut self, deadline: &Deadline) -> Result<String> {
        loop {
            if let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=end).collect();

                return Ok(String::from_utf8_lossy(&line).trim_end().to_owned());
            }

            deadline.check()?;
            let mut fresh = Vec::new();

            if let Ok(mut file) = fs::File::open(&self.path)
                && file.seek(SeekFrom::Start(self.offset)).is_ok()
            {
                let read = file.read_to_end(&mut fresh).unwrap_or(0);
                self.offset += read as u64;
            }

            if fresh.is_empty() {
                sleep(TAIL_POLL);
            }

            self.pending.extend(fresh);
        }
    }
}

/// Server timestamps for connect, commit and map of the first surface matching `role`.
pub fn first_surface(
    log: &mut LogTail,
    role: &str,
    start: i64,
    deadline: &Deadline,
) -> Result<(i64, i64, i64)> {
    let stamp = Regex::new(r"\bmono_ns=(\d+)").map_err(|e| e.to_string())?;
    let surface = Regex::new(r"\bsurface=(\d+) ").map_err(|e| e.to_string())?;
    let client =
        Regex::new(r"\bclient=(?:Some\()?(InnerClientId \{[^}]+\})").map_err(|e| e.to_string())?;
    let role = Regex::new(&format!("(?i){role}")).map_err(|e| format!("{role}: {e}"))?;
    let (mut connections, mut commits) = (Vec::new(), Vec::new());

    loop {
        let row = log.next(deadline)?;
        let (Some(time), Some(owner)) = (
            stamp.captures(&row).and_then(|c| c[1].parse::<i64>().ok()),
            client.captures(&row).map(|c| c[1].to_owned()),
        ) else {
            continue;
        };

        if row.ends_with("msg=client connected") {
            connections.push((owner, time));
            continue;
        }

        let Some(id) = surface.captures(&row).map(|c| c[1].to_owned()) else {
            continue;
        };

        if row.ends_with("msg=first commit") {
            commits.push((id, time));
        } else if time >= start && row.ends_with("msg=first map") && role.is_match(&row) {
            let find = |list: &[(String, i64)], key: &str| {
                list.iter()
                    .rev()
                    .find(|(name, _)| name == key)
                    .map(|(_, at)| *at)
            };

            let connect = find(&connections, &owner).ok_or("no connect record for the client")?;
            let commit = find(&commits, &id).ok_or("no first commit record for the surface")?;

            return Ok((connect, commit, time));
        }
    }
}
