//! `q [-s] CMD...`: run CMD, save full output to a log, print a bounded view.
//!
//! Default: all output when short or on failure (exit != 0, error, FAILED, panic), else first 40
//! and last 40 lines. `-s` (summary, for background runs): exit code, last 5 lines (last 100 on
//! failure) and the log path. The exit code is CMD's.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};

/// Lines of `bytes`, each keeping its newline.
fn lines(bytes: &[u8]) -> Vec<&[u8]> {
    bytes.split_inclusive(|&b| b == b'\n').collect()
}

fn tail(bytes: &[u8], count: usize) -> Vec<u8> {
    let all = lines(bytes);
    all[all.len().saturating_sub(count)..].concat()
}

fn head(bytes: &[u8], count: usize) -> Vec<u8> {
    lines(bytes)
        .into_iter()
        .take(count)
        .collect::<Vec<_>>()
        .concat()
}

fn has_problem(text: &str) -> bool {
    ["error", "FAILED", "panic"]
        .iter()
        .any(|word| text.contains(word))
}

/// The text `q` prints for a finished run.
fn view(log: &[u8], code: i32, summary: bool, path: &str) -> Vec<u8> {
    let newlines = log.iter().filter(|&&b| b == b'\n').count();
    let bad = code != 0 || has_problem(&String::from_utf8_lossy(log));
    let mut out = Vec::new();

    if summary {
        out.extend(format!("exit {code}\n").bytes());
        out.extend(tail(log, if code != 0 { 100 } else { 5 }));
        out.extend(format!("log: {path}\n").bytes());
    } else if bad || newlines <= 80 {
        out.extend_from_slice(log);

        if newlines > 80 {
            out.extend(format!("[q: full output shown, log at {path}]\n").bytes());
        }
    } else {
        out.extend(head(log, 40));
        out.extend(format!("[q: {} lines cut, full log at {path}]\n", newlines - 80).bytes());
        out.extend(tail(log, 40));
    }

    out
}

/// A fresh `/tmp/q-XXXXXX.log`.
fn make_log() -> std::io::Result<(PathBuf, File)> {
    const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
        ^ (u64::from(std::process::id()) << 32);

    loop {
        let name: String = (0..6)
            .map(|_| {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                ALPHABET[(seed >> 33) as usize % ALPHABET.len()] as char
            })
            .collect();
        let path = PathBuf::from(format!("/tmp/q-{name}.log"));

        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

/// Run the command with its output in `log`; the shell's exit codes for failures to start.
fn execute(args: &[String], mut log: File) -> i32 {
    let (Ok(out), Ok(err)) = (log.try_clone(), log.try_clone()) else {
        return 1;
    };

    match Command::new(&args[0])
        .args(&args[1..])
        .stdout(out)
        .stderr(err)
        .spawn()
    {
        Ok(mut child) => match child.wait() {
            Ok(status) => status
                .code()
                .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)),
            Err(_) => 1,
        },
        Err(error) => {
            let denied = error.kind() == std::io::ErrorKind::PermissionDenied;
            let reason = if denied {
                "Permission denied"
            } else {
                "No such file or directory"
            };
            let _ = writeln!(log, "q: {}: {reason}", args[0]);

            if denied { 126 } else { 127 }
        }
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let summary = args.first().is_some_and(|arg| arg == "-s");
    let command = &args[usize::from(summary)..];

    if command.is_empty() {
        eprintln!("usage: q [-s] CMD...");
        return ExitCode::from(64);
    }

    let Ok((path, file)) = make_log() else {
        eprintln!("q: cannot create a log file in /tmp");
        return ExitCode::FAILURE;
    };
    let code = execute(command, file);
    let log = std::fs::read(&path).unwrap_or_default();
    let shown = view(&log, code, summary, &path.display().to_string());
    let _ = std::io::stdout().write_all(&shown);

    ExitCode::from(code.clamp(0, 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(count: usize) -> Vec<u8> {
        (1..=count)
            .flat_map(|n| format!("line {n}\n").into_bytes())
            .collect()
    }

    #[test]
    fn short_success_shows_everything() {
        assert_eq!(view(&text(80), 0, false, "/l"), text(80));
    }

    #[test]
    fn long_success_is_cut_to_forty_and_forty() {
        let shown = String::from_utf8(view(&text(100), 0, false, "/l")).unwrap();

        assert!(shown.contains("line 40\n[q: 20 lines cut, full log at /l]\nline 61\n"));
        assert!(!shown.contains("line 41\n"));
    }

    #[test]
    fn failure_and_error_text_show_everything() {
        let shown = String::from_utf8(view(&text(100), 3, false, "/l")).unwrap();
        assert!(shown.ends_with("line 100\n[q: full output shown, log at /l]\n"));

        let mut log = text(100);
        log.extend(b"an error\n");
        assert!(
            String::from_utf8(view(&log, 0, false, "/l"))
                .unwrap()
                .contains("full output shown")
        );
    }

    #[test]
    fn summary_has_exit_tail_and_log() {
        let ok = String::from_utf8(view(&text(10), 0, true, "/l")).unwrap();
        assert_eq!(
            ok,
            "exit 0\nline 6\nline 7\nline 8\nline 9\nline 10\nlog: /l\n"
        );

        let bad = String::from_utf8(view(&text(200), 1, true, "/l")).unwrap();
        assert!(bad.starts_with("exit 1\nline 101\n") && bad.ends_with("line 200\nlog: /l\n"));
    }
}
