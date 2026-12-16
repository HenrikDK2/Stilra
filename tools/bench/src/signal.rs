//! Signals through `/bin/kill`: tools may neither use unsafe code nor depend on `libs`.

use std::{
    io,
    process::{Command, Stdio},
};

pub const KILL: i32 = 9;
pub const USR1: i32 = 10;

/// Sends `signal` to `pid`; a negative `pid` addresses the process group `-pid`.
pub fn send(pid: i32, signal: i32) -> io::Result<()> {
    let status = Command::new("kill")
        .args(["-s", &signal.to_string(), "--", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;

    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("kill {signal} {pid}: {status}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signalling_a_missing_process_fails_and_a_live_one_succeeds() {
        assert!(send(i32::MAX, USR1).is_err());
        assert!(send(i32::try_from(std::process::id()).unwrap(), 0).is_ok());
    }
}
