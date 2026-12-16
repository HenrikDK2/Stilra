//! Process identity and signalling helpers for `session`.

use crate::common::Result;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

pub fn start_token(pid: u32) -> Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).map_err(|e| e.to_string())?;
    let tail = stat.rsplit_once(')').ok_or("bad /proc stat")?.1;

    tail.split_whitespace()
        .nth(19)
        .map(String::from)
        .ok_or_else(|| "bad /proc stat".into())
}

/// Whether the process is gone (or a zombie nobody has reaped yet).
pub fn exited(pid: u32, token: &str) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return true;
    };

    let tail = stat.rsplit_once(')').map_or("", |s| s.1);

    tail.split_whitespace().next() == Some("Z") || start_token(pid).as_deref() != Ok(token)
}

pub fn signal(pid: u32, name: &str) {
    let _ = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(pid.to_string())
        .status();
}

pub fn wait_exit(pid: u32, token: &str, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;

    while !exited(pid, token) {
        if Instant::now() > deadline {
            return false;
        }

        std::thread::sleep(Duration::from_millis(10));
    }

    true
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;

    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|c| c.is_file())
}
