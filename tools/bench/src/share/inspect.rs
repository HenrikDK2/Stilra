//! What the share-real checks read from a running sandbox: the portal pid and the daemon logs.

use super::sandbox::Sandbox;
use crate::common::Result;
use std::fs;
use std::path::{Path, PathBuf};

impl Sandbox {
    /// Pid of the wm-portal process wm spawned.
    pub fn portal_pid(&self) -> Result<u32> {
        for entry in fs::read_dir("/proc").map_err(|e| e.to_string())?.flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };

            let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
                continue;
            };

            let (Some(open), Some(close)) = (stat.find('('), stat.rfind(')')) else {
                continue;
            };

            let parent = stat[close + 2..].split_whitespace().nth(1);

            if &stat[open + 1..close] == "wm-portal" && parent == Some(&self.wm_pid.to_string()) {
                return Ok(pid);
            }
        }

        Err("wm-portal not running".into())
    }

    /// Copies every daemon log out of the sandbox before it is deleted.
    pub fn save_logs(&self, directory: &Path) -> Result<()> {
        let _ = fs::remove_dir_all(directory);
        fs::create_dir_all(directory).map_err(|e| e.to_string())?;

        for entry in fs::read_dir(self.root.join("logs"))
            .map_err(|e| e.to_string())?
            .flatten()
        {
            fs::copy(entry.path(), directory.join(entry.file_name())).map_err(|e| e.to_string())?;
        }

        println!("logs: {}", directory.display());

        Ok(())
    }

    pub fn log_tails(&self) {
        let Ok(entries) = fs::read_dir(self.root.join("logs")) else {
            return;
        };

        let mut logs: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "log"))
            .collect();
        logs.sort();

        for log in logs {
            let text = String::from_utf8_lossy(&fs::read(&log).unwrap_or_default()).into_owned();
            let lines: Vec<&str> = text.lines().collect();
            let tail = lines[lines.len().saturating_sub(15)..].join("\n");
            let name = log.file_name().unwrap_or_default().to_string_lossy();
            println!("--- {name}\n{tail}");
        }
    }
}
