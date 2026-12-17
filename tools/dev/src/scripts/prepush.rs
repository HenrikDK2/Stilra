//! `prepush`: fast pre-push checks for changed paths only: rustfmt (content-hash cached), line
//! limit, code quality, ruff on changed Python, clippy -D warnings on affected crates, stilra-dev
//! tests when tools/dev or tools/common changed, docs when changed.

use super::fmt_check;
use crate::common::{Result, finish, process};
use std::collections::BTreeSet;
use std::process::{Command, ExitCode};

fn text(program: &str, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&process::stdout(program, args)?).into_owned())
}

fn changed() -> Result<Vec<String>> {
    let base = text("git", &["merge-base", "HEAD", "origin/dev"])
        .map(|out| out.trim().to_string())
        .unwrap_or_else(|_| "origin/dev".into());
    let mut names = BTreeSet::new();

    for out in [
        text(
            "git",
            &["diff", "--name-only", "--diff-filter=ACMR", &base, "--"],
        )?,
        text("git", &["ls-files", "--others", "--exclude-standard"])?,
    ] {
        names.extend(
            out.lines()
                .filter(|line| !line.is_empty())
                .map(str::to_string),
        );
    }

    Ok(names.into_iter().collect())
}

/// Run a command from the repository root with inherited output; a failure ends the run.
fn step(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .current_dir(crate::common::repo::root())
        .status()
        .map_err(|e| format!("{program}: {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(String::new())
    }
}

fn run_checks() -> Result<()> {
    let names = changed()?;
    let python: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| n.ends_with(".py"))
        .collect();
    let rust: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|n| n.ends_with(".rs") || *n == "Cargo.toml" || n.ends_with("/Cargo.toml"))
        .collect();

    fmt_check::check()?;
    step("just", &["tool", "check-lines"])?;
    step("just", &["tool", "check-quality"])?;

    if !python.is_empty() {
        for extra in [&[][..], &["--select", "I"][..]] {
            let mut args = vec!["check", "--quiet"];
            args.extend(extra);
            args.extend(["--target-version", "py311"]);
            args.extend(&python);
            step("ruff", &args)?;
        }

        let mut args = vec!["format", "--check", "--quiet", "--target-version", "py311"];
        args.extend(&python);
        step("ruff", &args)?;
    }

    if !rust.is_empty() {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.display().to_string();
        let mut args = vec!["affected"];
        args.extend(&rust);
        let affected = text(&exe, &args)?;
        let line = affected
            .lines()
            .find_map(|l| l.strip_prefix("just test-crates "));

        if let Some(packages) = line.filter(|l| !l.trim().is_empty()) {
            let mut args = vec!["clippy", "--quiet", "--locked"];
            args.extend(packages.split_whitespace());
            args.extend(["--all-targets", "--", "-D", "warnings"]);
            step("cargo", &args)?;
        }
    }

    if names
        .iter()
        .any(|n| n.starts_with("tools/dev/") || n.starts_with("tools/common/"))
    {
        step(
            "cargo",
            &["test", "--quiet", "--locked", "-p", "stilra-dev"],
        )?;
    }

    if names.iter().any(|n| n.ends_with(".md")) {
        step("just", &["check-docs"])?;
    }

    println!("prepush: ok");

    Ok(())
}

pub fn run(_args: &[String]) -> ExitCode {
    match run_checks() {
        Err(message) if message.is_empty() => ExitCode::FAILURE,
        other => finish(other),
    }
}
