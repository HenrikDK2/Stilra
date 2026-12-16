//! Signals to the compositor of a benchmark session.

use crate::common::Result;
use std::process::{Command, Stdio};

pub fn signal(pid: u32, name: &str) -> Result<()> {
    let status = Command::new("kill")
        .args([&format!("-{name}"), &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("kill: {e}"))?;

    status
        .success()
        .then_some(())
        .ok_or(format!("kill -{name} {pid} failed"))
}
