//! Profile capture of a private session through `stilra-profile sandbox` (replaces the Python
//! `stilra_profile.sandbox.Capture`): it samples until it is told to stop, then writes the dump,
//! `capture.json` and the report, and prints the capture directory.

use crate::client::Proc;
use crate::common::Result;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Capture {
    proc: Proc,
    finished: Option<PathBuf>,
}

/// The CLI next to the benchmark binaries, else the one on `PATH`.
pub fn tool(bin: &Path) -> PathBuf {
    let sibling = bin.join("stilra-profile");

    if sibling.is_file() {
        sibling
    } else {
        PathBuf::from("stilra-profile")
    }
}

impl Capture {
    /// Wrap a `stilra-profile sandbox` the caller spawned (stdout piped) in its own sandbox.
    pub fn adopt(proc: Proc) -> Capture {
        Capture {
            proc,
            finished: None,
        }
    }

    /// Stop sampling, wait for the dump and report, and return the capture directory.
    pub fn finish(&mut self) -> Result<PathBuf> {
        if let Some(directory) = &self.finished {
            return Ok(directory.clone());
        }

        let status = Command::new("kill")
            .args(["-TERM", &self.proc.pid.to_string()])
            .status()
            .map_err(|e| format!("kill: {e}"))?;

        if !status.success() {
            return Err("stilra-profile sandbox is not running".into());
        }

        let stdout = self.proc.stdout.as_mut().ok_or("capture has no stdout")?;
        let mut last = String::new();

        for line in stdout.lines() {
            let line = line.map_err(|e| e.to_string())?;

            if !line.trim().is_empty() {
                last = line;
            }
        }

        if last.is_empty() {
            return Err("stilra-profile sandbox printed no capture directory".into());
        }

        let directory = PathBuf::from(last.trim());
        self.finished = Some(directory.clone());

        Ok(directory)
    }
}
