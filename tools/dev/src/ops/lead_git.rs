//! Git calls of the lead tools: trimmed stdout, failures as one short message.

use crate::common::{Result, repo};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

pub fn raw(dir: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .arg("--no-pager")
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|error| Output {
            status: std::os::unix::process::ExitStatusExt::from_raw(1 << 8),
            stdout: Vec::new(),
            stderr: error.to_string().into_bytes(),
        })
}

pub fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

/// Last `count` characters of `text`.
pub fn tail_chars(text: &str, count: usize) -> String {
    let skip = text.chars().count().saturating_sub(count);

    text.chars().skip(skip).collect()
}

/// Stdout of `git ARGS` in `dir`; failure is `git A B failed: <stderr tail>`.
pub fn at(dir: &Path, args: &[&str]) -> Result<String> {
    let done = raw(dir, args);

    if !done.status.success() {
        let why = if done.stderr.is_empty() {
            &done.stdout
        } else {
            &done.stderr
        };

        return Err(format!(
            "git {} failed: {}",
            args.iter().take(2).copied().collect::<Vec<_>>().join(" "),
            tail_chars(&lossy(why), 300)
        ));
    }

    Ok(lossy(&done.stdout))
}

pub fn git(args: &[&str]) -> Result<String> {
    at(repo::root(), args)
}

/// Stdout of a git call, empty when it fails.
pub fn quiet(dir: &Path, args: &[&str]) -> String {
    let done = raw(dir, args);

    if done.status.success() {
        lossy(&done.stdout)
    } else {
        String::new()
    }
}

/// `git commit -q -F -` with `text` on stdin; returns the new HEAD sha.
pub fn commit(dir: &Path, text: &str) -> Result<String> {
    let mut child = Command::new("git")
        .args(["commit", "-q", "-F", "-"])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("commit failed: {error}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }

    let done = child
        .wait_with_output()
        .map_err(|error| format!("commit failed: {error}"))?;

    if !done.status.success() {
        let why = if done.stderr.is_empty() {
            &done.stdout
        } else {
            &done.stderr
        };

        return Err(format!("commit failed: {}", tail_chars(&lossy(why), 300)));
    }

    at(dir, &["rev-parse", "HEAD"])
}
