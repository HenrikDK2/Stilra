//! Fail when a journey opts out of the standard desktop outside the allowlist.
//!
//! `Journey` boots the default config plus the standard wallpaper. `Desktop::Own(reason)`
//! (or its own `wallpaper {` block in the case config) opts a case out; files doing so
//! must be listed in tools/scripts/checks/baselines/own-desktop-allowlist, and listed files
//! that no longer opt out must leave the list.

use super::allowlist::Allowlist;
use crate::common::finish;
use std::process::ExitCode;

const ALLOWLIST: Allowlist = Allowlist {
    list: "tools/scripts/checks/baselines/own-desktop-allowlist",
    pattern: r"Desktop::Own\(",
    needles: &["Desktop::Own("],
    exempt: &[":!libs/support/journey/src/desktop.rs"],
    rule: "own-desktop",
    problem: "opts out of the standard desktop",
    fix: "drop the opt-out, or list the file with its reason",
    stale: "no longer opts out of the standard desktop",
};

pub fn run(_args: &[String]) -> ExitCode {
    finish(ALLOWLIST.check())
}
