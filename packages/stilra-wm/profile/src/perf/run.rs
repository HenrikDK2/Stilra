//! Subprocess runs with Python `subprocess.run` semantics: timeout, text decoding and
//! `OSError` wording.

use super::{TIMEOUT, tool_env};
use crate::diagnostics::{self, Stage};
use crate::py::repr_str;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Maximum stdout/stderr bytes retained from a single tool invocation.
const MAX_OUTPUT: usize = 64 * 1024 * 1024;

/// Python `subprocess.CompletedProcess` as `command` returns it.
#[derive(Debug, Default)]
pub struct Completed {
    pub returncode: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Python `subprocess.run(..., text=True)` output decoding: universal newlines.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// Python `command(argv, input=...)`: run with a 60 s timeout; spawn failures and timeouts become
/// exit status 1 with the error as stderr.
pub fn command<S: AsRef<OsStr>>(argv: &[S], input: Option<&str>) -> Completed {
    let diagnostic = diagnostics::stage(diagnostics::command_stage(argv[0].as_ref()));
    let failed = |stderr: String| Completed {
        returncode: 1,
        stdout: String::new(),
        stderr,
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

    let stdin = child.stdin.take();
    let payload = input.unwrap_or("").to_owned();
    let writer = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(payload.as_bytes());
        }
    });
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();

            if let Some(mut pipe) = pipe {
                let _ = pipe
                    .by_ref()
                    .take(MAX_OUTPUT as u64)
                    .read_to_end(&mut bytes);
                let mut discard = [0u8; 8192];

                while matches!(pipe.read(&mut discard), Ok(n) if n > 0) {}
            }

            bytes
        })
    };

    let stdout = reader(
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let stderr = reader(
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let deadline = crate::host::deadline_ns(TIMEOUT);

    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if stilra_sys::time::monotonic_ns() < deadline => {
                crate::host::pause(Duration::from_millis(2));
            }
            _ => break None,
        }
    };

    diagnostic.child_finished(child.id(), status.map(exit_code));
    let Some(status) = status else {
        let _ = child.kill();
        let _ = diagnostics::during(Stage::CommandReap, || child.wait());
        let _ = diagnostics::during(Stage::StdinJoin, || writer.join());
        let _ = diagnostics::during(Stage::StdoutJoin, || stdout.join());
        let _ = diagnostics::during(Stage::StderrJoin, || stderr.join());
        let words: Vec<String> = argv
            .iter()
            .map(|word| repr_str(&word.as_ref().to_string_lossy()))
            .collect();
        return failed(format!(
            "Command '[{}]' timed out after 60 seconds",
            words.join(", ")
        ));
    };

    let _ = diagnostics::during(Stage::StdinJoin, || writer.join());
    let stdout = diagnostics::during(Stage::StdoutJoin, || stdout.join()).unwrap_or_default();
    let stderr = diagnostics::during(Stage::StderrJoin, || stderr.join()).unwrap_or_default();

    Completed {
        returncode: exit_code(status),
        stdout: text(&stdout),
        stderr: text(&stderr),
    }
}

/// Python `Popen.returncode`: the exit code, or minus the terminating signal.
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;

    status
        .code()
        .unwrap_or_else(|| -status.signal().unwrap_or(0))
}

/// Python `str(OSError)` for a failed spawn: `[Errno 2] No such file or directory: 'perf'`.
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
