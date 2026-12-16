//! Fail when a session-crate source reads real time outside the allowlist.
//!
//! Journeys on the virtual clock (the Rust journey harness) advance only time read through
//! stilra-sys monotonic_ns and Timer. `Instant::now` or `thread::sleep` in code that runs in a
//! journey session keeps real time and stalls or races a skip, so new callers must use the
//! stilra-sys clock or be listed in tools/scripts/checks/baselines/vclock-time-allowlist. Listed files that no
//! longer match must leave the list.

use super::report::{CONTRACTS, finding, locate_any};
use crate::common::{Result, finish, process, repo};
use std::collections::BTreeSet;
use std::process::ExitCode;

const ALLOWLIST: &str = "tools/scripts/checks/baselines/vclock-time-allowlist";
const PATTERN: &str = "Instant::now|thread::sleep";

fn callers() -> Result<BTreeSet<String>> {
    let args = [
        "grep",
        "-lE",
        PATTERN,
        "--",
        "packages/**/*.rs",
        "libs/**/*.rs",
        ":!**/tests/**",
        ":!**/benches/**",
        ":!**/examples/**",
        ":!**/*test*.rs",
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
                &locate_any(path, &["Instant::now", "thread::sleep"]),
                "real-time-read",
                &format!("reads real time ({PATTERN})"),
                "use stilra-sys monotonic_ns or Timer",
                CONTRACTS,
            )
        })
        .collect();
    issues.extend(
        listed
            .difference(&found)
            .map(|path| format!("{path}: no longer reads real time; remove it from {ALLOWLIST}")),
    );

    if issues.is_empty() {
        return Ok(());
    }

    Err(issues.join("\n"))
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
