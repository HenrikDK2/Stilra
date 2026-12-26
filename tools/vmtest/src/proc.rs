//! Child processes with a hard time limit and partial output kept on expiry.

use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Captured {
    /// Exit code, or the negated signal number (Python `returncode`); None when killed on expiry.
    pub status: Option<i32>,
    pub bytes: Vec<u8>,
    pub timed_out: bool,
}

/// Run `command` with stdout captured (stderr discarded) and kill it after `limit`.
pub fn capture(command: Command, limit: Duration) -> io::Result<Captured> {
    capture_with(command, limit, |child| {
        let group = format!("-{}", child.id());
        Command::new("kill")
            .args(["-KILL", "--", &group])
            .status()
            .map(|status| status.success())
    })
}

fn capture_with(
    mut command: Command,
    limit: Duration,
    signal_group: impl FnOnce(&mut Child) -> io::Result<bool>,
) -> io::Result<Captured> {
    let (mut output, writer) = UnixStream::pair()?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    drop(command);
    let deadline = Instant::now() + limit;
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    let mut eof = false;

    // Keep draining after the excerpt fills. Wait for EOF before reaping
    // so the process group ID cannot be reused while a descendant writes.
    let result = (|| -> io::Result<_> {
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            if left.is_zero() {
                break;
            }

            if eof {
                if let Some(status) = child.try_wait()? {
                    return Ok(Some(status));
                }

                std::thread::sleep(left.min(Duration::from_millis(5)));
                continue;
            }

            output.set_read_timeout(Some(left))?;
            match output.read(&mut chunk) {
                Ok(0) => eof = true,
                Ok(n) => {
                    let room = crate::diagnostics::COMMAND_BYTES - bytes.len();
                    bytes.extend_from_slice(&chunk[..n.min(room)]);
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::WouldBlock
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(None)
    })();

    if !matches!(result, Ok(Some(_))) {
        let killed = signal_group(&mut child);
        // The last group member can exit after the deadline and before kill.
        // Confirm that exit before accepting a nonzero signal status.
        let exited = child.try_wait()?.is_some();
        if !exited {
            if !matches!(killed, Ok(true)) {
                child.kill()?;
            }

            child.wait()?;
        }

        if !killed? && !exited {
            return Err(io::Error::other("could not stop collector process group"));
        }
    }

    let status = result?;
    Ok(Captured {
        status: status.and_then(|s| s.code().or_else(|| s.signal().map(|signal| -signal))),
        bytes,
        timed_out: status.is_none(),
    })
}

/// `strerror` text of an I/O error, or its kind name when it carries no OS error.
pub fn strerror(error: &io::Error) -> String {
    let text = error.to_string();

    match text.find(" (os error") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// The Python exception class name an I/O failure would have had.
pub fn error_class(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "FileNotFoundError",
        io::ErrorKind::PermissionDenied => "PermissionError",
        io::ErrorKind::TimedOut => "TimeoutError",
        _ => "OSError",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exited_group_at_deadline_preserves_partial_output() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf partial; exec sleep 60"]);
        let result = capture_with(command, Duration::from_secs(1), |child| {
            // Complete the exit in the gap before the group signal is issued.
            child.kill()?;
            child.wait()?;
            Ok(false)
        })
        .unwrap();
        assert!(result.timed_out);
        assert_eq!(result.status, None);
        assert_eq!(result.bytes, b"partial");
    }

    #[test]
    fn failed_signal_for_a_live_group_is_an_error() {
        let mut command = Command::new("sleep");
        command.arg("60");
        let result = capture_with(command, Duration::ZERO, |_| Ok(false));
        assert!(matches!(result, Err(error) if error.to_string().contains("could not stop")));
    }
}
