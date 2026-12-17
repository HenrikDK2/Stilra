//! Fail when a journey samples the screen without waiting for the apps to settle outside
//! the allowlist.
//!
//! `Journey::frame`, `shot` and `until_frame` sample only once no app thread works, so a
//! case never reads a frame an app is still loading into. `frame_unsettled`,
//! `until_frame_unsettled` and `frames_unsettled` (with a reason) skip that wait for
//! cases that check an unsettled state on purpose; reading the fixture's frame directly bypasses it. Files
//! doing either must be listed in tools/scripts/checks/baselines/unsettled-frame-allowlist;
//! listed files that no longer match must leave the list.

use super::report::{CONTRACTS, finding, locate_any};
use crate::common::{Result, finish, process, repo};
use std::collections::BTreeSet;
use std::process::ExitCode;

const ALLOWLIST: &str = "tools/scripts/checks/baselines/unsettled-frame-allowlist";
const PATTERN: &str = r"frames?_unsettled\(|Control::frame\(|Fixture::frame\(|fixture\.frame\(\)";
const NEEDLES: &[&str] = &[
    "frame_unsettled(",
    "frames_unsettled(",
    "Control::frame(",
    "Fixture::frame(",
    "fixture.frame()",
];

fn callers() -> Result<BTreeSet<String>> {
    let args = [
        "grep",
        "-lE",
        PATTERN,
        "--",
        "packages/**/*.rs",
        "libs/**/*.rs",
        ":!libs/support/journey/src/journey.rs",
        ":!libs/support/journey/src/journey/settle.rs",
        ":!packages/stilra-wm/main/src/testing/**",
        // The journey-wm host forwards a client's already settled `Journey::frame`.
        ":!packages/stilra-wm/journey/src/host.rs",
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
                "unsettled-frame",
                "samples the screen before the apps settle",
                "use Journey::frame, shot or until_frame",
                CONTRACTS,
            )
        })
        .collect();
    issues.extend(listed.difference(&found).map(|path| {
        format!("{path}: no longer samples unsettled frames; remove it from {ALLOWLIST}")
    }));

    if issues.is_empty() {
        return Ok(());
    }

    Err(issues.join("\n"))
}

pub fn run(_args: &[String]) -> ExitCode {
    finish(check())
}
