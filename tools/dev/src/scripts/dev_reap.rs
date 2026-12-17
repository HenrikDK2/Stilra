//! Signal cleanup without signal handlers. `dev` starts `stilra-dev dev --reap` in its own process
//! group with a pipe as stdin and tells it which child runs and which attempt files exist. When the
//! pipe reaches end of file with work still recorded, `dev` died (SIGINT, SIGTERM, ...): the reaper
//! removes the files, stops the child with SIGTERM and, after half a second, SIGKILL. It keeps the
//! caller's stdout and stderr open until then, so readers see the end only after cleanup.

use super::dev_env::Env;
use std::ffi::OsStr;
use std::io::{BufRead, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::time::Duration;

/// The `dev` side: records to the reaper's stdin.
pub struct Reaper {
    process: Child,
    input: Option<ChildStdin>,
}

impl Reaper {
    pub fn start(env: &Env) -> std::io::Result<Self> {
        let mut process = Command::new(std::env::current_exe()?)
            .args(["dev", "--reap"])
            .env_clear()
            .envs(env)
            .stdin(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let input = process.stdin.take();
        Ok(Self { process, input })
    }

    fn send(&mut self, record: &[u8]) {
        if let Some(input) = &mut self.input {
            let mut line = record.to_vec();
            line.push(0);
            let _ = input.write_all(&line);
        }
    }

    pub fn child(&mut self, pid: u32) {
        self.send(format!("pid:{pid}").as_bytes());
    }

    pub fn child_done(&mut self) {
        self.send(b"nopid");
    }

    pub fn file(&mut self, path: &Path) {
        let mut record = b"file:".to_vec();
        record.extend_from_slice(path.as_os_str().as_bytes());
        self.send(&record);
    }

    pub fn clear(&mut self) {
        self.send(b"clear");
    }
}

impl Drop for Reaper {
    fn drop(&mut self) {
        self.clear();
        drop(self.input.take());
        let _ = self.process.wait();
    }
}

/// `dev --reap`: wait for end of input, then clean up whatever is still recorded.
pub fn run() -> ExitCode {
    let mut pid = None;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut input = std::io::stdin().lock();
    let mut record = Vec::new();
    loop {
        record.clear();
        match input.read_until(0, &mut record) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let text = record.strip_suffix(b"\0").unwrap_or(&record);
        if let Some(path) = text.strip_prefix(b"file:") {
            files.push(PathBuf::from(OsStr::from_bytes(path)));
        } else if let Some(number) = text.strip_prefix(b"pid:") {
            pid = std::str::from_utf8(number)
                .ok()
                .and_then(|n| n.parse::<u32>().ok());
        } else if text == b"nopid" {
            pid = None;
        } else if text == b"clear" {
            pid = None;
            files.clear();
        }
    }
    for file in &files {
        let _ = std::fs::remove_file(file);
    }
    if let Some(pid) = pid {
        stop(pid);
    }
    ExitCode::SUCCESS
}

/// Whether `pid` still runs (a zombie has finished).
fn alive(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.trim_start().chars().next())
        .is_some_and(|state| state != 'Z')
}

fn signal(name: &str, pid: u32) {
    let _ = Command::new("kill")
        .args([name, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// SIGTERM, up to 0.5 s for the child to exit, then SIGKILL.
fn stop(pid: u32) {
    signal("-TERM", pid);
    for _ in 0..10 {
        if !alive(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    signal("-KILL", pid);
}
