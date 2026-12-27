//! Finding and building the `journey-wm` host binary.
//!
//! `STILRA_JOURNEY_WM` names a prebuilt host. Otherwise the host lives beside the test
//! executable (`<target>/<profile>/journey-wm`) and is built with cargo once per test run
//! (nextest's run id, else this test process), before the case environment is entered,
//! so a compositor edit reaches the next run without rebuilding any app test crate. A
//! file lock lets one case of a run build while the others wait for it.

use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The host binary's path; set for the case process by [`ensure`].
pub(crate) const VARIABLE: &str = "STILRA_JOURNEY_WM";
const BIN: &str = "journey-wm";
const PACKAGE: &str = "wm-journey";

/// The host binary for this case process (set by the harness before the re-exec).
pub(super) fn binary() -> PathBuf {
    std::env::var_os(VARIABLE)
        .unwrap_or_else(|| panic!("journey: {VARIABLE} unset; cases start through `run`"))
        .into()
}

/// The host binary, built first when this test run has not built it yet.
pub(crate) fn ensure() -> PathBuf {
    if let Some(path) = std::env::var_os(VARIABLE) {
        return path.into();
    }

    let exe = std::env::current_exe().expect("test executable path");
    let dir = crate::desktop::profile_dir(&exe);
    crate::desktop::build_once(&dir, BIN, build)
}

fn build(dir: &Path) {
    let profile = match dir.file_name().and_then(|n| n.to_str()) {
        Some("debug") | None => "dev",
        Some(name) => name,
    };
    let target = dir.parent().expect("target folder");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
        .args(["build", "--locked", "--profile", profile, "-p", PACKAGE])
        .args(["--bin", BIN, "--features", "stilra-sys/test-switches"])
        .arg("--target-dir")
        .arg(target)
        .status()
        .expect("journey: run cargo to build journey-wm");

    assert!(
        status.success() && dir.join(BIN).is_file(),
        "journey: building {BIN} failed ({status})"
    );
}
