//! Fail when a journey opts out of the standard desktop outside the allowlist.
//!
//! `Journey` boots the default config plus the standard wallpaper. `Desktop::Own(reason)`
//! (or its own `wallpaper {` block in the case config) opts a case out; files doing so
//! must be listed in tools/scripts/checks/baselines/own-desktop-allowlist, and listed files
//! that no longer opt out must leave the list.

use super::report::{CONTRACTS, finding, locate_any};
use crate::common::{Result, finish, process, repo};
use std::collections::BTreeSet;
use std::process::ExitCode;

const ALLOWLIST: &str = "tools/scripts/checks/baselines/own-desktop-allowlist";
const PATTERN: &str = r"Desktop::Own\(";
const NEEDLES: &[&str] = &["Desktop::Own("];

fn callers() -> Result<BTreeSet<String>> {
    let args = [
        "grep",
        "-lE",
        PATTERN,
        "--",
        "packages/**/*.rs",
        "libs/**/*.rs",
        ":!libs/support/journey/src/desktop.rs",
    ];
    let output = process::capture("git", &args)?;

    // Exit 1 means no match.
    if !matches!(output.status.code(), Some(0 | 1)) {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    Ok(String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .map(String::from)
        .collect())
}

fn allowed() -> Result<BTreeSet<String>> {
    let text = std::fs::read_to_string(repo::root().join(ALLOWLIST))
        .map_err(|e| format!("{ALLOWLIST}: {e}"))?;

    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(String::from)
        .collect())
}

pub fn check() -> Result<()> {
    let (found, listed) = (callers()?, allowed()?);
    let mut issues: Vec<String> = found
        .difference(&listed)
        .map(|path| {
            finding(
                &locate_any(path, NEEDLES),
                "own-desktop",
                "opts out of the standard desktop",
                "drop the opt-out, or list the file with its reason",
                CONTRACTS,
            )
        })
        .collect();
    issues.extend(listed.difference(&found).map(|path| {
        format!("{path}: no longer opts out of the standard desktop; remove it from {ALLOWLIST}")
    }));

    if issues.is_empty() {
        return Ok(());
    }

    Err(issues.join("\n"))
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
