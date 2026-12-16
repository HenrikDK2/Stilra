//! Check Python style with ruff while Python sources remain; format coverage is required for
//! every Python source except the listed exclusions.

use super::sources;
use crate::common::{Result, finish, process};
use std::process::ExitCode;

/// Format exclusions, each with its reason. Every other Python source is format-checked.
const FORMAT_EXCLUDED: &[(&str, &str)] = &[];

fn ruff(args: &[&str], files: &[String]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }

    let mut all: Vec<&str> = args.to_vec();
    all.push("--quiet");
    // tomllib is stdlib from 3.11; without this ruff sorts it as third-party.
    all.extend(["--target-version", "py311"]);
    all.extend(files.iter().map(String::as_str));

    if process::passes("ruff", &all)? {
        return Ok(());
    }

    Err(format!("ruff {} failed", args.join(" ")))
}

pub fn check() -> Result<()> {
    let files: Vec<String> = sources::source_files(&crate::common::git::working_files(&[
        "scripts", "packages", "libs", "tools",
    ])?)
    .into_iter()
    .filter(|name| !name.ends_with(".rs"))
    .collect();
    let enabled: Vec<String> = files
        .iter()
        .filter(|name| !FORMAT_EXCLUDED.iter().any(|(path, _)| path == name))
        .cloned()
        .collect();

    ruff(&["check"], &files)?;

    ruff(&["format", "--check"], &enabled)
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
