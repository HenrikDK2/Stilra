//! Helpers for the bench children of a session: prefix reads, kill, bounded waits, PATH lookup.

use super::lines::Kid;
use crate::common::Result;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(1);

/// Line with the given prefix from a bench child.
pub fn prefixed(kid: &Kid, prefix: &str, timeout: Duration) -> Result<String> {
    let lines = kid.out.as_ref().ok_or("child has no stdout pipe")?;

    lines.receive(Some(prefix), timeout, true, &kid.name)
}

fn signal(name: &str, target: &str) {
    let _ = Command::new("kill")
        .args([name, "--", target])
        .stderr(Stdio::null())
        .status();
}

/// Kill the process group of a bench child and reap it.
pub fn stop(kid: &mut Kid) {
    signal("-KILL", &format!("-{}", kid.pid()));
    let _ = kid.child.wait();
}

/// Ask a child to end (SIGTERM).
pub fn terminate(kid: &Kid) {
    signal("-TERM", &kid.pid().to_string());
}

/// Exit status of a child within `timeout`; the child is killed when it does not end.
pub fn wait_exit(kid: &mut Kid, timeout: Duration) -> Result<ExitStatus> {
    let end = Instant::now() + timeout;

    loop {
        if let Some(status) = kid.child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }

        if Instant::now() > end {
            stop(kid);

            return Err(format!("{} did not exit", kid.name));
        }

        sleep(POLL);
    }
}

/// First regular file called `program` on `PATH`.
pub fn which(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
}
