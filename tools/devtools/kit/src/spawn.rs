//! Running commands with both output streams in a log file.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// `target/kit/NAME.log` under the repository root, its folder created.
pub fn log_path(root: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = root.join("target/kit");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(dir.join(format!("{name}.log")))
}

/// Starts `command` writing stdout and stderr to `log`.
pub fn start(command: &mut Command, log: &Path) -> Result<Child, String> {
    let file = File::create(log).map_err(|e| format!("cannot create {}: {e}", log.display()))?;
    let copy = file
        .try_clone()
        .map_err(|e| format!("cannot share {}: {e}", log.display()))?;
    command
        .stdout(file)
        .stderr(copy)
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", command.get_program().display()))
}

/// Waits for `child` and returns its exit code (128 + signal when killed) and the log.
pub fn finish(mut child: Child, log: &Path) -> Result<(i32, String), String> {
    use std::os::unix::process::ExitStatusExt as _;
    let status = child.wait().map_err(|e| format!("cannot wait: {e}"))?;
    let code = status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0));
    let bytes = std::fs::read(log).map_err(|e| format!("cannot read {}: {e}", log.display()))?;
    Ok((code, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Runs `command` to completion with its output in `log`.
pub fn logged(command: &mut Command, log: &Path) -> Result<(i32, String), String> {
    let child = start(command, log)?;
    finish(child, log)
}

/// The last `count` lines of `text`, with a note of how many were cut.
pub fn tail(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let cut = lines.len().saturating_sub(count);
    let mut out = String::new();
    if cut > 0 {
        crate::say!(out, "  ... {cut} earlier lines in the log\n");
    }
    for line in &lines[cut..] {
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tail_says_what_it_cut() {
        assert_eq!(
            tail("a\nb\nc\n", 2),
            "  ... 1 earlier lines in the log\nb\nc\n"
        );
        assert_eq!(tail("a\n", 5), "a\n");
    }

    #[test]
    fn logged_keeps_both_streams_and_the_code() {
        let log = std::env::temp_dir().join(format!("kit-spawn-{}.log", std::process::id()));
        let mut command = Command::new("sh");
        command.args(["-c", "echo out; echo err >&2; exit 3"]);
        let (code, text) = logged(&mut command, &log).unwrap();
        std::fs::remove_file(&log).unwrap();
        assert_eq!(code, 3);
        assert!(text.contains("out\n") && text.contains("err\n"), "{text}");
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let log = std::env::temp_dir().join(format!("kit-missing-{}.log", std::process::id()));
        let result = logged(&mut Command::new("/nonexistent/kit-program"), &log);
        std::fs::remove_file(&log).unwrap();
        assert!(result.unwrap_err().contains("cannot start"));
    }
}
