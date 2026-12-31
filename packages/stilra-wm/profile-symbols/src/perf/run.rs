//! Tool runs with a timeout, their output as text and failures as an exit status.

use super::{TIMEOUT, tool_env};
use crate::diagnostics::{self, Stage};
use crate::py::repr_str;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

const MIB: usize = 1024 * 1024;
/// Maximum stdout/stderr bytes retained from a single tool invocation.
const MAX_OUTPUT: usize = 64 * MIB;

/// What a finished tool left behind.
#[derive(Debug, Default)]
pub struct Completed {
    pub returncode: i32,
    pub stdout: String,
    pub stderr: String,
    /// The tool succeeded but printed more than is kept: `stdout` is only the start, and
    /// `returncode` and `stderr` report a failure to callers that need all of it.
    pub cut: bool,
}

/// What a pipe delivered, and whether more came than is kept.
#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    cut: bool,
}

/// Nonblocking pipes keep an inherited descriptor from outliving the command deadline.
fn capture(mut pipe: impl Read, limit: usize, deadline: u64) -> std::io::Result<Captured> {
    let mut captured = Captured::default();
    let mut buffer = [0; 8192];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => return Ok(captured),
            Ok(n) => {
                let keep = n.min(limit - captured.bytes.len());
                captured.bytes.extend_from_slice(&buffer[..keep]);
                captured.cut |= keep < n;
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                crate::host::pause(Duration::from_millis(2))
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }

        check_deadline(deadline)?;
    }
}
fn check_deadline(deadline: u64) -> std::io::Result<()> {
    if stilra_sys::time::monotonic_ns() >= deadline {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "tool pipe timed out",
        ));
    }
    Ok(())
}
fn send_input(mut input: impl Write, mut data: &[u8], deadline: u64) -> std::io::Result<()> {
    while !data.is_empty() {
        check_deadline(deadline)?;
        match input.write(data) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => data = &data[n..],
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                crate::host::pause(Duration::from_millis(2))
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
fn joined<T>(worker: std::thread::JoinHandle<std::io::Result<T>>) -> std::io::Result<T> {
    worker
        .join()
        .map_err(|_| std::io::Error::other("tool pipe worker panicked"))?
}

/// Output as text, every line ending a newline.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// Run with a 60 s timeout; spawn failures and timeouts become
/// exit status 1 with the error as stderr.
pub fn command<S: AsRef<OsStr>>(argv: &[S], input: Option<&str>) -> Completed {
    command_within(argv, input, MAX_OUTPUT)
}

/// [`command`] keeping at most `limit` bytes of each output.
fn command_within<S: AsRef<OsStr>>(argv: &[S], input: Option<&str>, limit: usize) -> Completed {
    let _stall = stilra_log::StallGuard::start("profile", "command", 10_000);
    let diagnostic = diagnostics::stage(diagnostics::command_stage(argv[0].as_ref()));
    let failed = |stderr: String| Completed {
        returncode: 1,
        stderr,
        ..Completed::default()
    };

    let mut process = Command::new(&argv[0]);
    process
        .args(&argv[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::inherit()
    });
    tool_env(&mut process);

    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(error) => return failed(os_error(&error, argv[0].as_ref())),
    };
    diagnostic.child_started(child.id());

    let deadline = crate::host::deadline_ns(TIMEOUT);
    let stdin = child.stdin.take();
    let payload = input.unwrap_or("").to_owned();
    let writer = std::thread::spawn(move || {
        if let Some(stdin) = stdin {
            stilra_sys::inherit::nonblocking(&stdin)?;
            send_input(stdin, payload.as_bytes(), deadline)?;
        }
        Ok(())
    });
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    let stdout = std::thread::spawn(move || {
        stilra_sys::inherit::nonblocking(&stdout)?;
        capture(stdout, limit, deadline)
    });
    let stderr = std::thread::spawn(move || {
        stilra_sys::inherit::nonblocking(&stderr)?;
        capture(stderr, limit, deadline)
    });

    let status = wait_for_command(&mut child, deadline);
    diagnostic.child_finished(child.id(), status.as_ref().ok().copied().map(exit_code));
    let mut failures = Vec::new();
    if let Err(reason) = &status {
        failures.push(reason.clone());
        if let Err(error) = child.kill() {
            failures.push(format!("kill failed: {error}"));
        }
        if let Err(error) = diagnostics::during(Stage::CommandReap, || child.wait()) {
            failures.push(format!("reap failed: {error}"));
        }
    }

    let input = diagnostics::during(Stage::StdinJoin, || joined(writer));
    let stdout = diagnostics::during(Stage::StdoutJoin, || joined(stdout));
    let stderr = diagnostics::during(Stage::StderrJoin, || joined(stderr));
    let Ok(status) = status else {
        for error in [input.err(), stdout.err(), stderr.err()]
            .into_iter()
            .flatten()
        {
            failures.push(error.to_string());
        }

        let program = repr_str(&argv[0].as_ref().to_string_lossy());
        return failed(format!("Command {program} {}", failures.join(", ")));
    };

    let (stdout, stderr) = match input
        .and(stdout)
        .and_then(|stdout| stderr.map(|stderr| (stdout, stderr)))
    {
        Ok(pipes) => pipes,
        Err(error) => return failed(format!("tool pipe failed: {error}")),
    };

    if stderr.cut && status.success() {
        return failed(format!("tool stderr truncated: {}", text(&stderr.bytes)));
    }

    let mut result = Completed {
        returncode: exit_code(status),
        stdout: text(&stdout.bytes),
        stderr: text(&stderr.bytes),
        cut: stdout.cut && status.success(),
    };

    if result.cut {
        result.returncode = 1;
        result.stderr = format!(
            "{} printed more than {} MiB",
            repr_str(&argv[0].as_ref().to_string_lossy()),
            limit / MIB
        );
    }

    result
}

/// The exit code, or minus the terminating signal.
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;

    status
        .code()
        .unwrap_or_else(|| -status.signal().unwrap_or(0))
}

/// A failed start as text: `[Errno 2] No such file or directory: 'perf'`.
pub fn os_error(error: &std::io::Error, program: &OsStr) -> String {
    let message = error.to_string();
    let message = message
        .split(" (os error")
        .next()
        .unwrap_or(&message)
        .to_owned();

    match error.raw_os_error() {
        Some(code) => format!(
            "[Errno {code}] {message}: {}",
            repr_str(&program.to_string_lossy())
        ),
        None => message,
    }
}

#[cfg(test)]
mod tests;

fn wait_for_command(
    child: &mut std::process::Child,
    deadline: u64,
) -> Result<std::process::ExitStatus, String> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if stilra_sys::time::monotonic_ns() < deadline => {
                crate::host::pause(Duration::from_millis(2))
            }
            Ok(None) => break Err("timed out after 60 seconds".to_owned()),
            Err(error) => break Err(format!("wait failed: {error}")),
        }
    }
}
