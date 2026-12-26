//! Process identity and signalling helpers for a private session.

use crate::common::Result;
use std::fs;
use std::io::{self, ErrorKind};
use std::process::Command;
use std::time::{Duration, Instant};

const ESRCH: i32 = 3;

/// A live process's kernel start token. Only absence or a dead state counts as termination.
pub fn identity(pid: u32) -> Result<Option<String>> {
    let path = format!("/proc/{pid}/stat");
    read_identity(&path, fs::read_to_string(&path))
}

fn read_identity(path: &str, stat: io::Result<String>) -> Result<Option<String>> {
    let stat = match stat {
        Ok(stat) => stat,
        // Linux can return ESRCH when the task exits after its stat file was opened.
        Err(error)
            if error.kind() == ErrorKind::NotFound || error.raw_os_error() == Some(ESRCH) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(format!("{path}: {error}")),
    };
    parse_stat(&stat).map_err(|error| format!("{path}: {error}"))
}

fn parse_stat(stat: &str) -> Result<Option<String>> {
    let (_, tail) = stat.rsplit_once(')').ok_or("bad process stat")?;
    let mut fields = tail.split_whitespace();
    if matches!(
        fields.next().ok_or("missing process state")?,
        "Z" | "X" | "x"
    ) {
        return Ok(None);
    }

    let token = fields.nth(18).ok_or("missing process start token")?;
    if !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid process start token".into());
    }
    Ok(Some(token.into()))
}

pub fn start_token(pid: u32) -> Result<String> {
    identity(pid)?.ok_or_else(|| format!("process {pid} has exited"))
}

pub fn exited(pid: u32, token: &str) -> Result<bool> {
    Ok(identity(pid)?.as_deref() != Some(token))
}

pub fn signal(pid: u32, token: &str, name: &str) -> Result<bool> {
    if exited(pid, token)? {
        return Ok(false);
    }

    match send_signal(pid, name) {
        Ok(()) => Ok(true),
        Err(_) if exited(pid, token)? => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn send_signal(pid: u32, name: &str) -> Result<()> {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg("--")
        .arg(pid.to_string())
        .status()
        .map_err(|error| format!("signal {name} to process {pid}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("signal {name} to process {pid}: {status}"))
    }
}

pub fn wait_exit(pid: u32, token: &str, limit: Duration) -> Result<bool> {
    let deadline = Instant::now() + limit;

    while !exited(pid, token)? {
        if Instant::now() >= deadline {
            return Ok(false);
        }

        std::thread::sleep(Duration::from_millis(10));
    }

    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_identity_distinguishes_dead_invalid_and_reused_pids() {
        assert_eq!(parse_stat("10 (has a ) in the name) Z").unwrap(), None);
        assert!(parse_stat("10 (incomplete) R 1 2").is_err());
        let pid = std::process::id();
        assert!(!exited(pid, &start_token(pid).unwrap()).unwrap());
        assert!(!signal(pid, "not-current", "TERM").unwrap());
    }

    #[test]
    fn identity_handles_a_task_disappearing_during_the_proc_read() {
        let path = "/proc/fixture/stat";
        assert_eq!(
            read_identity(path, Err(ErrorKind::NotFound.into())).unwrap(),
            None
        );
        assert_eq!(
            read_identity(path, Err(io::Error::from_raw_os_error(ESRCH))).unwrap(),
            None
        );
        let denied = read_identity(path, Err(ErrorKind::PermissionDenied.into())).unwrap_err();
        assert!(denied.contains(path));
        assert!(read_identity(path, Ok("invalid stat".into())).is_err());
    }
}
