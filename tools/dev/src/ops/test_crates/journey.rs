//! The `journey-wm` host that app journeys drive (stilra-journey's `Remote`), built before
//! nextest starts. The first case of a run would build it otherwise; built here, a cold
//! build never counts against a case's nextest timeout.

use super::{sandboxed, strings, test_profile};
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
    "--profile",
];

/// Whether a selected package (every package when none is) has journeys on `journey-wm`.
fn drives_journey_wm(packages: &[Package], selected: &[String]) -> bool {
    packages
        .iter()
        // perf-ok: the few names given on the command line
        .filter(|p| selected.is_empty() || selected.contains(&p.name))
        .any(|p| p.dependencies.iter().any(|d| d.name == "stilra-journey"))
}

/// Builds `journey-wm` when the run executes journeys that drive it; nonzero is the
/// build's failure.
pub(super) fn prebuild(
    packages: &[Package],
    selected: &[String],
    arguments: &[String],
    timeout: &str,
) -> i32 {
    let no_run = arguments.iter().any(|a| a == "--no-run");

    if no_run || !drives_journey_wm(packages, selected) {
        return 0;
    }

    let mut build = strings(BUILD);
    build.push(test_profile());
    sandboxed("test-crates-journey-wm", &build, timeout)
}
