//! Own the foreground worker and inherited helpers, including perf's detached session.

use crate::common::Result;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const OWNER: &str = "STILRA_BENCH_COLLECTOR_OWNER";
pub(super) const POLL: Duration = Duration::from_millis(5);
const CLEANUP: Duration = Duration::from_secs(2);
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) struct Owned {
    marker: String,
    children: Vec<Child>,
    closed: bool,
}

impl Owned {
    pub(super) fn new(session: &Path) -> Self {
        Self {
            marker: format!(
                "{}:{}:{}",
                session.display(),
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ),
            children: Vec::new(),
            closed: false,
        }
    }

    pub(super) fn spawn(&mut self, command: &mut Command) -> Result<usize> {
        command.env(OWNER, &self.marker).process_group(0);
        let child = command.spawn().map_err(|e| e.to_string())?;
        self.children.push(child);
        Ok(self.children.len() - 1)
    }

    pub(super) fn status(&mut self, index: usize) -> Result<Option<ExitStatus>> {
        self.children[index].try_wait().map_err(|e| e.to_string())
    }

    pub(super) fn close(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        let deadline = Instant::now() + CLEANUP;
        loop {
            let signal =
                processes(&self.marker, deadline).and_then(|owners| signal(&owners, deadline));
            // Direct children remain safely addressable even if a wrapper removed its marker.
            for child in &mut self.children {
                if child.try_wait().map_err(|e| e.to_string())?.is_none() {
                    let _ = child.kill();
                }
            }
            signal?;
            let mut reaped = true;
            for child in &mut self.children {
                reaped &= child.try_wait().map_err(|e| e.to_string())?.is_some();
            }
            if reaped && processes(&self.marker, deadline)?.is_empty() {
                self.closed = true;
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err("profile helper cleanup exceeded 2 seconds".into());
            }
            std::thread::sleep(POLL);
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[derive(Clone, Copy)]
struct Process {
    pid: u32,
    started: u64,
}

fn generation(pid: u32) -> Option<(char, u64)> {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let mut fields = text.rsplit_once(") ")?.1.split_whitespace();
    let state = fields.next()?.chars().next()?;
    let started = fields.nth(18)?.parse().ok()?;
    Some((state, started))
}

fn processes(marker: &str, deadline: Instant) -> Result<Vec<Process>> {
    let expected = format!("{OWNER}={marker}");
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc").map_err(|e| e.to_string())? {
        if Instant::now() >= deadline {
            return Err("profile helper inventory exceeded cleanup deadline".into());
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        let Some((state, started)) = generation(pid) else {
            continue;
        };
        if matches!(state, 'Z' | 'X') {
            continue;
        }
        let Ok(file) = File::open(entry.path().join("environ")) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file.take(4 * 1024 * 1024).read_to_end(&mut bytes).is_ok()
            && bytes
                .split(|byte| *byte == 0)
                .any(|value| value == expected.as_bytes())
            && generation(pid).is_some_and(|(_, current)| current == started)
        {
            found.push(Process { pid, started });
        }
    }
    Ok(found)
}

fn signal(owners: &[Process], deadline: Instant) -> Result<()> {
    let pids: Vec<_> = owners
        .iter()
        .filter(|process| {
            generation(process.pid).is_some_and(|(_, started)| started == process.started)
        })
        .map(|process| process.pid.to_string())
        .collect();
    if pids.is_empty() {
        return Ok(());
    }
    let mut child = Command::new("kill")
        .args(["-KILL", "--"])
        .args(pids)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("signal profile helpers: {e}"))?;
    loop {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            // Exits may race with signaling; the owner scan verifies termination afterwards.
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.try_wait();
            return Err("profile helper signal command timed out".into());
        }
        std::thread::sleep(POLL);
    }
}
