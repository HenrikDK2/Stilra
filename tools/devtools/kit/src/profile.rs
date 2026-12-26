//! `profile [--top N] -- CMD...`: sample CMD with `perf record`, then list the hottest symbols.
//! User space only, frame-pointer call chains: what `perf_event_paranoid=2` allows.

use std::process::Command;

use crate::{Outcome, code_byte, root, say, sayln, spawn, split_command};

/// Log lines shown when recording fails.
const TAIL: usize = 30;

fn top(before: &[String]) -> Result<usize, String> {
    match before {
        [] => Ok(25),
        [flag, n] if flag == "--top" => n.parse().map_err(|_| format!("`{n}` is not a count")),
        _ => Err("usage: just profile [--top N] -- CMD...".to_string()),
    }
}

/// The first `count` user-space rows of `perf report --stdio`, without comments, blank lines and padding.
pub fn rows(report: &str, count: usize) -> String {
    let mut out = String::new();
    let kept = report
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        // Kernel samples: user-space events still land on kernel entry points.
        .filter(|line| !line.split_whitespace().any(|word| word == "[k]"));
    for line in kept.take(count) {
        // perf pads columns to its widest symbol and ends rows with empty `-` columns.
        let mut words: Vec<&str> = line.split_whitespace().collect();
        while words.last() == Some(&"-") {
            words.pop();
        }
        sayln!(out, "  {}", words.join("  "));
    }
    out
}

pub fn main(args: &[String], out: &mut String) -> Outcome {
    let (before, command) = split_command(args)?;
    let count = top(before)?;
    let root = root()?;
    let log = spawn::log_path(&root, "profile")?;
    let data = root.join("target/kit/perf.data");
    let mut record = Command::new("perf");
    record
        .args([
            "record",
            "--quiet",
            "-e",
            "cycles:u",
            "-g",
            "--user-callchains",
        ])
        .args(["-F", "999", "-o"])
        .arg(&data)
        .arg("--")
        .args(command);
    let (code, text) = spawn::logged(&mut record, &log)?;
    if code != 0 {
        say!(
            out,
            "profile: `{}` exited {code}; log {}\n{}",
            command.join(" "),
            log.display(),
            spawn::tail(&text, TAIL)
        );
        return Ok(code_byte(code));
    }
    let report = Command::new("perf")
        .args(["report", "--stdio", "--no-children", "-g", "none"])
        .args(["--percent-limit", "0.5"])
        .args(["--sort", "dso,symbol", "-i"])
        .arg(&data)
        .output()
        .map_err(|e| format!("cannot run perf report: {e}"))?;
    if !report.status.success() {
        return Err(format!(
            "perf report: {}",
            String::from_utf8_lossy(&report.stderr).trim()
        ));
    }
    sayln!(
        out,
        "profile: {}; full: perf report -i {}",
        log.display(),
        data.display()
    );
    say!(
        out,
        "{}",
        rows(&String::from_utf8_lossy(&report.stdout), count)
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_defaults_and_parses() {
        assert_eq!(top(&[]), Ok(25));
        assert_eq!(top(&["--top".into(), "5".into()]), Ok(5));
        assert!(top(&["--top".into(), "x".into()]).is_err());
        assert!(top(&["5".into()]).is_err());
    }

    #[test]
    fn rows_skip_comments_and_blanks() {
        let report = "# Samples: 10\n#\n\n    50.00%  [unknown]  [k] 0000\n    40.00%  a     [.] f       -   -  \n    20.00%  a  [.] g\n    10.00%  b  [.] h\n";
        assert_eq!(
            rows(report, 2),
            "  40.00%  a  [.]  f\n  20.00%  a  [.]  g\n"
        );
    }
}
