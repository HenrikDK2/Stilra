//! Refresh the compositor and wallpaper used by app journeys before planning the test run.

use super::{sandboxed, strings};
use crate::common::cargo::Package;

const BUILD: &[&str] = &[
    "cargo",
    "flow-build",
    "--quiet",
    "--locked",
    "-p",
    "wm-journey",
    "--bin",
    "journey-wm",
    "-p",
    "stilra-wallpaper",
    "--bin",
    "stilra-wallpaper",
    "--profile",
];

/// Whether a selected package (every package when none is) has journeys on `journey-wm`.
pub(super) fn required(packages: &[Package], selected: &[String], arguments: &[String]) -> bool {
    !arguments.iter().any(|arg| arg == "--no-run")
        && packages
            .iter()
            // perf-ok: the few names given on the command line
            .filter(|p| selected.is_empty() || selected.contains(&p.name))
            .any(|p| p.dependencies.iter().any(|d| d.name == "stilra-journey"))
}

/// A pre-existing executable still needs a Cargo freshness check.
pub(super) fn prebuild(profile: &str, timeout: &str) -> i32 {
    let mut build = strings(BUILD);
    build.push(profile.into());
    sandboxed("test-crates-journey-wm", &build, timeout)
}
