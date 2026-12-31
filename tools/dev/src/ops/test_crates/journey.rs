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

/// wm's journeys spawn `examples/flow-client`. A test run does not produce it: the example has
/// `test = true`, so nextest builds its test harness instead of the program.
const FLOW_CLIENT: &[&str] = &[
    "cargo",
    "flow-build",
    "--quiet",
    "--locked",
    "-p",
    "wm-flow-client",
    "--example",
    "flow-client",
    "--profile",
];

/// Whether this run includes wm's tests, which need the flow client.
fn needs_flow_client(packages: &[Package], selected: &[String], arguments: &[String]) -> bool {
    !arguments.iter().any(|arg| arg == "--no-run")
        && packages
            .iter()
            // perf-ok: the few names given on the command line
            .any(|p| p.name == "stilra-wm" && (selected.is_empty() || selected.contains(&p.name)))
}

/// Builds the programs the selected tests start but a test build does not; returns the
/// first failing exit code.
pub(super) fn prepare(
    packages: &[Package],
    selected: &[String],
    arguments: &[String],
    profile: &str,
    timeout: &str,
) -> i32 {
    let mut code = 0;

    if required(packages, selected, arguments) {
        code = prebuild("test-crates-journey-wm", BUILD, profile, timeout);
    }

    if code == 0 && needs_flow_client(packages, selected, arguments) {
        code = prebuild("test-crates-flow-client", FLOW_CLIENT, profile, timeout);
    }

    code
}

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
fn prebuild(name: &str, command: &[&str], profile: &str, timeout: &str) -> i32 {
    let mut build = strings(command);
    build.push(profile.into());
    sandboxed(name, &build, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str) -> Package {
        Package {
            name: name.into(),
            edition: "2024".into(),
            manifest: "Cargo.toml".into(),
            targets: Vec::new(),
            dependencies: Vec::new(),
        }
    }

    #[test]
    fn runs_with_wm_tests_build_the_flow_client() {
        let packages = [package("stilra-wm"), package("stilra-files")];

        assert!(needs_flow_client(&packages, &[], &[]));
        assert!(needs_flow_client(&packages, &strings(&["stilra-wm"]), &[]));
        assert!(!needs_flow_client(
            &packages,
            &strings(&["stilra-files"]),
            &[]
        ));
        assert!(!needs_flow_client(&packages, &[], &strings(&["--no-run"])));
        assert!(!needs_flow_client(&[package("fixture")], &[], &[]));
    }
}
