//! Short default output for git and fmt. Options given on the command line are never
//! overridden; the full output is always in the log.

use crate::{execute, kind::Kind, log, report::Run};
use std::io::{self, BufReader, Seek as _};
use std::path::Path;
use std::time::Instant;

const FMT_FILES: usize = 20;
const WIDTH: usize = 160;

pub fn short(line: &str) -> String {
    match line.char_indices().nth(WIDTH) {
        None => line.to_string(),
        Some((at, _)) => format!("{}…", &line[..at]),
    }
}

/// Without a flag, `status` is short with the branch, `log` is ten one-liners and `show` is a
/// stat. Any flag means the caller chose the shape.
pub fn git_defaults(args: &mut Vec<String>, at: usize) {
    if args[at + 1..].iter().any(|a| a.starts_with('-')) {
        return;
    }
    let extra: &[&str] = match args[at].as_str() {
        "status" => &["--short", "--branch"],
        "log" => &["-n", "10", "--oneline"],
        "show" => &["--stat"],
        _ => &[],
    };
    for (n, flag) in extra.iter().enumerate() {
        args.insert(at + 1 + n, (*flag).to_string());
    }
}

/// rustfmt groups the hunks for a file together.
#[derive(Default)]
struct Files {
    shown: Vec<String>,
    last: String,
    count: usize,
}

impl Files {
    fn line(&mut self, line: &str) {
        let Some(rest) = line.strip_prefix("Diff in ") else {
            return;
        };
        let rest = rest.trim_end_matches(':');
        let path = match rest.split_once(" at line ") {
            Some((path, _)) => path,
            None => rest.rsplit_once(':').map_or(rest, |(path, _)| path),
        };
        if self.last == path || self.shown.iter().any(|f| f == path) {
            return;
        }

        self.last = path.to_owned();
        self.count += 1;
        if self.shown.len() < FMT_FILES {
            self.shown.push(short(path));
        }
    }
}

fn failed(
    file: &mut std::fs::File,
    path: &Path,
    code: i32,
    started: Instant,
) -> io::Result<String> {
    file.rewind()?;
    Run {
        kind: Kind::Fmt,
        command: "fmt",
        code,
        log_path: &path.display().to_string(),
        seconds: started.elapsed().as_secs_f64(),
    }
    .report(BufReader::new(file))
}

/// Check first to learn which files change, then format.
pub fn format(args: &[String], cwd: &Path) -> io::Result<(String, i32)> {
    let mut check = args.to_vec();
    if !check.iter().any(|a| a == "--") {
        check.push("--".to_string());
    }
    check.push("--check".to_string());
    let (mut file, path) = log::create(cwd)?;
    let started = Instant::now();
    let code = execute(&check, file.try_clone()?)?;
    if code == 0 {
        return Ok((format!("fmt: clean log: {}", path.display()), 0));
    }

    file.rewind()?;
    let mut files = Files::default();
    log::lines(BufReader::new(&file), |line| files.line(line))?;
    if files.count == 0 {
        return Ok((failed(&mut file, &path, code, started)?, code));
    }

    let (mut file, path) = log::create(cwd)?;
    let started = Instant::now();
    let code = execute(args, file.try_clone()?)?;
    if code != 0 {
        return Ok((failed(&mut file, &path, code, started)?, code));
    }

    let mut out = vec![format!("fmt: {} files changed", files.count)];
    let cut = files.count - files.shown.len();
    out.extend(files.shown);
    if cut > 0 {
        out.push(format!("cut: {cut} more files"));
    }
    Ok((out.join("\n"), 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults(line: &str) -> String {
        let mut args: Vec<String> = line.split(' ').map(str::to_string).collect();
        let at = args
            .iter()
            .position(|a| !a.starts_with('-') && a != "git")
            .unwrap_or(1);
        git_defaults(&mut args, at);
        args.join(" ")
    }

    #[test]
    fn git_defaults_apply_only_without_flags() {
        assert_eq!(defaults("git status"), "git status --short --branch");
        assert_eq!(defaults("git log"), "git log -n 10 --oneline");
        assert_eq!(defaults("git show HEAD"), "git show --stat HEAD");
        assert_eq!(defaults("git log -n 50"), "git log -n 50");
        assert_eq!(defaults("git show -p"), "git show -p");
    }

    #[test]
    fn rustfmt_diff_lines_name_each_file_once() {
        let log = "Diff in /w/a.rs:3:\n-x\nDiff in /w/a.rs:9:\nDiff in /w/b.rs at line 2:\n";
        let mut files = Files::default();
        log.lines().for_each(|line| files.line(line));
        assert_eq!(files.shown, ["/w/a.rs", "/w/b.rs"]);
        assert_eq!(files.count, 2);
    }
}
