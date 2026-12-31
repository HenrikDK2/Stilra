//! Hand one finished capture to `stilra report --profile`, the one issue-report writer
//!.

use crate::py::repr_str;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(300);
const OUTPUT_LIMIT: usize = 1 << 20;

/// Write the report zip for `directory`; failure to zip must never lose the capture.
pub fn publish(directory: &Path) -> Option<PathBuf> {
    let argv = [
        "stilra".to_owned(),
        "report".into(),
        "--profile".into(),
        directory.to_string_lossy().into_owned(),
    ];

    match run(&argv) {
        Ok(stdout) => String::from_utf8_lossy(&stdout)
            .lines()
            .last()
            .map(PathBuf::from),
        Err(error) => {
            eprintln!("stilra-profile: zip failed: {error}");
            None
        }
    }
}

/// Run `argv` for at most 300 s; anything but success is an error that names it.
fn run(argv: &[String]) -> Result<Vec<u8>, String> {
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]);
    let listed = format!(
        "[{}]",
        argv.iter()
            .map(|word| repr_str(word))
            .collect::<Vec<_>>()
            .join(", ")
    );

    match stilra_sys_proc::process_output::run_timeout(command, TIMEOUT, || false, OUTPUT_LIMIT) {
        Ok((status, stdout)) if status.success() => Ok(stdout),
        Ok((status, _)) => {
            use std::os::unix::process::ExitStatusExt;
            let code = status
                .code()
                .unwrap_or_else(|| -status.signal().unwrap_or(0));

            Err(if code < 0 {
                format!(
                    "Command '{listed}' died with <Signals.{}: {}>.",
                    signal_name(-code),
                    -code
                )
            } else {
                format!("Command '{listed}' returned non-zero exit status {code}.")
            })
        }
        Err(error) if error.kind() == io::ErrorKind::TimedOut => Err(format!(
            "Command '{listed}' timed out after {} seconds",
            TIMEOUT.as_secs()
        )),
        Err(error) => Err(format!(
            "{}: {}",
            crate::host::errno_text(&error),
            repr_str(&argv[0])
        )),
    }
}

fn signal_name(signal: i32) -> &'static str {
    match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        6 => "SIGABRT",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        15 => "SIGTERM",
        _ => "SIG?",
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    #[test]
    fn exception_text() {
        let missing = super::run(&["/nonexistent/stilra".into(), "report".into()]).unwrap_err();
        assert_eq!(
            missing,
            "[Errno 2] No such file or directory: '/nonexistent/stilra'"
        );
        let failed = super::run(&["false".into()]).unwrap_err();
        assert_eq!(
            failed,
            "Command '['false']' returned non-zero exit status 1."
        );
        assert_eq!(
            super::run(&["echo".into(), "a\nb".into()]).unwrap(),
            b"a\nb\n"
        );
    }
}
