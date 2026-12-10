//! `review`: branch status, stat and a scoped or small patch (port of review.py).

use crate::common::{process, repo};
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};

const BASE: &str = "main...HEAD";
const PATCH_LIMIT: usize = 400;
/// Lock files change mechanically: the stat lists them, the patch body skips them.
const QUIET_FILES: [&str; 2] = [":(exclude)Cargo.lock", ":(exclude)flake.lock"];

fn git_inherit(args: &[&str]) -> Result<(), i32> {
    let status = Command::new("git")
        .arg("--no-pager")
        .args(args)
        .current_dir(repo::root())
        .status()
        .map_err(|_| 1)?;

    if status.success() {
        Ok(())
    } else {
        Err(status.code().unwrap_or(1))
    }
}

fn review(paths: &[String]) -> Result<(), i32> {
    git_inherit(&["status", "--short"])?;
    git_inherit(&["diff", "--stat", BASE])?;

    if !paths.is_empty() {
        let mut args = vec!["diff", BASE, "--"];
        args.extend(paths.iter().map(String::as_str));

        return git_inherit(&args);
    }

    let mut args = vec!["--no-pager", "diff", BASE, "--", "."];
    args.extend(QUIET_FILES);
    let patch = process::stdout("git", &args).map_err(|_| 1)?;

    if patch.split(|b| *b == b'\n').count() - usize::from(patch.ends_with(b"\n")) > PATCH_LIMIT {
        println!("Patch exceeds {PATCH_LIMIT} lines. Run just review <paths...>.");
    } else {
        let _ = std::io::stdout().write_all(&patch);
    }

    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    let _ = Stdio::null();

    match review(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
    }
}
