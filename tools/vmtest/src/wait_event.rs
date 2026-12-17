//! Wait in the guest for a journal record, reading past records and then following new ones.
//!
//! On failure the output holds the recent journal and the failure-only session diagnostics;
//! diagnostics never replace the original failure.

use crate::proc::{capture, error_class};
use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use stilra_tool_common::rx::Regex;
use stilra_tool_common::shlex::quote;

pub const WAIT: Duration = Duration::from_secs(90);
pub const GUEST_EVIDENCE: &str = "/tmp/shared/guest";
const EXCERPT_CHARS: usize = 8192;

/// Runs one shell command line with a time limit, returning its status and combined output.
pub type Runner<'a> = &'a dyn Fn(&str, Duration) -> io::Result<(i32, String)>;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Matched,
    Ended,
    Expired,
}

/// Read lines until one matches `pattern`, the stream ends or `limit` passes.
pub fn follow(lines: &Receiver<Vec<u8>>, pattern: &Regex, limit: Duration) -> Outcome {
    let deadline = Instant::now() + limit;

    loop {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return Outcome::Expired;
        };

        match lines.recv_timeout(left) {
            // `$` anchors at the end of the text: the line's newline must not count.
            Ok(line)
                if pattern
                    .is_match(String::from_utf8_lossy(&line).trim_end_matches(['\n', '\r'])) =>
            {
                return Outcome::Matched;
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout) => return Outcome::Expired,
            Err(RecvTimeoutError::Disconnected) => return Outcome::Ended,
        }
    }
}

/// Diagnostics must never replace a failed readiness check.
pub fn diagnose(runner: Runner, collector: &[String]) -> String {
    let mut words: Vec<&str> = vec!["timeout", "--kill-after=2s", "20s"];
    words.extend(collector.iter().map(String::as_str));
    words.extend(["collect", GUEST_EVIDENCE]);
    let command: Vec<String> = words.iter().map(|word| quote(word)).collect();

    match runner(&command.join(" "), Duration::from_secs(25)) {
        Ok((status, output)) => {
            let excerpt: String = output.chars().take(EXCERPT_CHARS).collect();

            format!(
                "session diagnostics exit={status}; shared guest/session-diagnostics.json\n{excerpt}\n"
            )
        }
        Err(error) => format!(
            "session diagnostics unavailable ({})\n",
            error_class(&error)
        ),
    }
}

/// The output of a failed wait: the original evidence first, then the diagnostics.
pub fn failure_report(body: &str, collector: &[String], runner: Runner) -> String {
    format!("{body}{}", diagnose(runner, collector))
}

fn shell(command: &str, limit: Duration) -> io::Result<(i32, String)> {
    let mut process = Command::new("sh");
    process.args(["-c", &format!("{command} 2>&1")]);
    let done = capture(process, limit)?;

    if done.timed_out {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "command timed out"));
    }

    Ok((
        done.status.unwrap_or(-1),
        String::from_utf8_lossy(&done.bytes).into_owned(),
    ))
}

fn spawn_follow(filters: &[String]) -> io::Result<(std::process::Child, Receiver<Vec<u8>>)> {
    let mut child = Command::new("journalctl")
        .args(["--boot", "--follow", "--lines=all", "--output=cat"])
        .args(filters)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let (sender, lines) = mpsc::channel();

    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut raw = Vec::new();

        while reader
            .read_until(b'\n', &mut raw)
            .is_ok_and(|read| read > 0)
        {
            if sender.send(std::mem::take(&mut raw)).is_err() {
                break;
            }
        }
    });

    Ok((child, lines))
}

/// Exit status of `wait-event PATTERN [FILTER...]`; text for the driver goes to stdout.
pub fn run(pattern: &str, filters: &[String]) -> i32 {
    let Ok(regex) = Regex::new(pattern) else {
        eprintln!("invalid pattern {pattern}");
        return 1;
    };
    let mut body = String::new();

    match spawn_follow(filters) {
        Ok((mut child, lines)) => {
            let outcome = follow(&lines, &regex, WAIT);
            let _ = child.kill();
            let _ = child.wait();

            if outcome == Outcome::Matched {
                return 0;
            }

            if outcome == Outcome::Ended {
                body.extend(["journal ended before ", pattern, "\n"]);
            }
        }
        Err(error) => body.extend(["journalctl: ", &error.to_string(), "\n"]),
    }

    let mut recent = vec!["journalctl", "--boot", "--no-pager", "-n", "40"];
    recent.extend(filters.iter().map(String::as_str));
    let recent: Vec<String> = recent.iter().map(|word| quote(word)).collect();

    if let Ok((_, text)) = shell(&recent.join(" "), Duration::from_secs(30)) {
        body.push_str(&text);
    }

    let me = std::env::current_exe()
        .map_or_else(|_| "stilra-vmtest".to_string(), |p| p.display().to_string());
    print!("{}", failure_report(&body, &[me], &shell));

    1
}
