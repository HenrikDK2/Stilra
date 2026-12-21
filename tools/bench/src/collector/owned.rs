//! Own the foreground worker and inherited helpers, including perf's detached session.

use super::scan::{Look, OWNER, Process, generation, look, observation, processes};
use crate::common::Result;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub(super) const POLL: Duration = Duration::from_millis(5);
/// Failure-only inventory: finding the owners walks all of `/proc`, which on a loaded host
/// takes far longer than reading the few rows afterwards, so each has its own budget.
const SCAN_BUDGET: Duration = Duration::from_millis(500);
const ROW_BUDGET: Duration = Duration::from_millis(100);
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

    /// Failure-only observations before cleanup; no arguments or environment are emitted.
    pub(super) fn diagnose(&self, timeout: Instant) {
        let owners = processes(&self.marker, Instant::now() + SCAN_BUDGET, &look).map(|s| s.owners);
        let deadline = Instant::now() + ROW_BUDGET;
        let complete = owners.is_ok();
        let candidates = owners.as_ref().map_or(0, Vec::len);
        let mut rows = 0;
        let mut stderr = io::stderr().lock();
        if let Ok(owners) = owners {
            for process in owners.into_iter().take(32) {
                if Instant::now() >= deadline {
                    break;
                }
                let Some(
                    [
                        state,
                        parent,
                        group,
                        user,
                        system,
                        child_user,
                        child_system,
                        rss,
                    ],
                ) = observation(process)
                else {
                    continue;
                };
                let pid = process.pid;
                let start_ticks = process.started;
                let after_timeout_ns = Instant::now().saturating_duration_since(timeout).as_nanos();
                let row = format!(
                    "profile-owned {{\"schema_version\":1,\"event\":\"process\",\"pid\":{pid},\"start_ticks\":{start_ticks},\"state_code\":{state},\"parent_pid\":{parent},\"process_group\":{group},\"user_ticks\":{user},\"system_ticks\":{system},\"waited_child_user_ticks\":{child_user},\"waited_child_system_ticks\":{child_system},\"rss_pages\":{rss},\"after_timeout_ns\":{after_timeout_ns}}}\n"
                );
                let _ = stderr.write_all(row.as_bytes());
                rows += 1;
            }
        }
        let after_timeout_ns = Instant::now().saturating_duration_since(timeout).as_nanos();
        let _ = writeln!(
            stderr,
            "profile-owned {{\"schema_version\":1,\"event\":\"inventory\",\"inventory_complete\":{complete},\"candidates\":{candidates},\"rows\":{rows},\"row_limit\":32,\"scan_budget_ms\":500,\"row_budget_ms\":100,\"after_timeout_ns\":{after_timeout_ns}}}"
        );
        let _ = stderr.flush();
    }

    pub(super) fn close(&mut self) -> Result<()> {
        self.close_with(&look)
    }

    fn close_with(&mut self, look: &Look) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        let deadline = Instant::now() + CLEANUP;
        loop {
            let signal = processes(&self.marker, deadline, look)
                .and_then(|scan| signal(&scan.owners, deadline));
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
            let left = processes(&self.marker, deadline, look)?;
            if reaped && left.owners.is_empty() && !left.starting {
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

#[cfg(test)]
mod tests;
