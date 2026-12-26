//! Publish one ready session process while its child handle is still owned by startup.

use crate::common::Result;
use crate::common::persist;
use std::path::Path;
use std::process::Child;
use std::time::{Duration, Instant};

pub(super) fn publish(child: &mut Child, state: &Path) -> Result<(u32, String)> {
    write_state(child.id(), state).map_err(|error| with_cleanup(child, error))
}

pub(super) fn with_cleanup(child: &mut Child, error: String) -> String {
    match rollback_publication(child) {
        Ok(()) => error,
        Err(cleanup) => format!("{error}\ncleanup after session startup failed: {cleanup}"),
    }
}

fn write_state(pid: u32, state: &Path) -> Result<(u32, String)> {
    let token = super::start_token(pid)
        .map_err(|error| format!("session state {}: process {pid}: {error}", state.display()))?;
    persist::write(state, format!("[{pid}, \"{token}\"]").as_bytes())
        .map_err(|error| format!("session state {}: {error}", state.display()))?;
    Ok((pid, token))
}

fn rollback_publication(child: &mut Child) -> Result<()> {
    let stopped = child.kill();
    let reaped = reap_publication_child(child, Instant::now() + Duration::from_secs(5));

    match (stopped, reaped) {
        (_, Ok(())) => Ok(()),
        (Ok(()), Err(error)) => Err(error),
        (Err(stop), Err(reap)) => Err(format!("stop process {}: {stop}; {reap}", child.id())),
    }
}

fn reap_publication_child(child: &mut Child, deadline: Instant) -> Result<()> {
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Err(error) => return Err(format!("reap process {}: {error}", child.id())),
            Ok(None) => {}
        }

        if Instant::now() >= deadline {
            return Err(format!("timed out reaping process {}", child.id()));
        }

        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
#[path = "../../tests/session_publication/mod.rs"]
mod tests;
