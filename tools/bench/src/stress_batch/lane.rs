//! One batch per build lane: two batches on a lane would rebuild over each other's worktree and
//! target directory, so a lock file names the pid that owns it.

use crate::common::Result;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

const DIR: &str = ".target/stress-batch";

/// Held while a batch runs; releases the lane when dropped.
pub struct Lock(PathBuf);

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Whether `pid` is a running `stress-batch` (a reused pid of another program is not).
fn batch_alive(pid: u32) -> bool {
    fs::read(format!("/proc/{pid}/cmdline"))
        .is_ok_and(|cmd| String::from_utf8_lossy(&cmd).contains("stress-batch"))
}

/// The pid a lane lock names, if the file can be read and parsed.
fn owner_pid(path: &std::path::Path) -> Option<u32> {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| t.trim().parse::<u32>().ok())
}

/// Take the lane, or say which batch has it.
pub fn acquire(lane: &str) -> Result<Lock> {
    let dir = PathBuf::from(DIR);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("lane-{lane}.lock"));
    for _ in 0..2 {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let _ = writeln!(file, "{}", std::process::id());
                return Ok(Lock(path));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let owner = owner_pid(&path);
                if let Some(pid) = owner.filter(|p| batch_alive(*p)) {
                    return Err(format!(
                        "lane {lane} is already used by the stress-batch with pid {pid} ({}); wait for it, or pass another --lane NAME",
                        path.display()
                    ));
                }
                // The owner died without releasing the lane.
                let _ = fs::remove_file(&path);
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Err(format!(
        "cannot take lane {lane}: {} keeps reappearing",
        path.display()
    ))
}
