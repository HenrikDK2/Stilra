//! Running child processes from the repository root.

use super::{Result, repo};
use std::process::{Command, Output, Stdio};

/// Run to completion with captured output.
pub fn capture(program: &str, args: &[&str]) -> Result<Output> {
    Command::new(program)
        .args(args)
        .current_dir(repo::root())
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{program}: {error}"))
}

/// Run and return stdout when the exit status is zero; otherwise stderr is the error.
pub fn stdout(program: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = capture(program, args)?;

    if output.status.success() {
        return Ok(output.stdout);
    }

    let stderr = String::from_utf8_lossy(&output.stderr);

    Err(format!(
        "{program} {} failed: {}",
        args.join(" "),
        stderr.trim()
    ))
}

/// Run with inherited output; true on exit 0.
pub fn passes(program: &str, args: &[&str]) -> Result<bool> {
    Command::new(program)
        .args(args)
        .current_dir(repo::root())
        .status()
        .map(|status| status.success())
        .map_err(|error| format!("{program}: {error}"))
}
