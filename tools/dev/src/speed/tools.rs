//! Warm tool timings: lint, docs check, test selection, launcher overhead and the crate tests.

use super::rows::{Row, median, time_command, time_ok};
use crate::common::repo;
use std::process::Command;

const LAUNCHER_RUNS: usize = 10;
const DEV: &str = "tools/scripts/dev/dev";
const LAUNCHER: &str = "tools/scripts/dev/stilra-dev";

/// A command run through the pinned dev shell wrapper.
pub fn dev(args: &[&str]) -> Command {
    let mut command = Command::new(repo::root().join(DEV));
    command.args(args).current_dir(repo::root());

    command
}

/// One warm run: an untimed warm-up, then the timed run.
fn warm(metric: &str, args: &[&str], note: &str) -> Row {
    if let Err(error) = time_ok(&mut dev(args)) {
        return Row::failed(metric, format!("warm-up: {error}"));
    }

    match time_ok(&mut dev(args)) {
        Ok(seconds) => Row::new(metric, seconds, note),
        Err(error) => Row::failed(metric, error),
    }
}

/// `just lint`, `just check-docs` and `just affected` (selection only: it prints commands).
pub fn warm_checks() -> Vec<Row> {
    vec![
        warm("just lint", &["just", "lint"], "warm"),
        warm("just check-docs", &["just", "check-docs"], "warm"),
        warm(
            "just affected",
            &["just", "affected"],
            "warm, selection only",
        ),
    ]
}

/// The launcher's median over `LAUNCHER_RUNS` warm runs of a no-op invocation.
pub fn launcher() -> Row {
    let run = || {
        let mut command = Command::new(repo::root().join(LAUNCHER));
        command.arg("--help").current_dir(repo::root());

        time_command(&mut command, None)
    };
    let samples: Result<Vec<f64>, String> = std::iter::once(run())
        .chain((0..LAUNCHER_RUNS).map(|_| run()))
        .skip(1)
        .collect();

    match samples {
        Ok(mut samples) => Row::new(
            "launcher stilra-dev",
            median(&mut samples),
            format!("median of {LAUNCHER_RUNS}"),
        ),
        Err(error) => Row::failed("launcher stilra-dev", error),
    }
}

/// `just test-crates -p stilra-files`: wall time of one crate's tests, builds included.
pub fn crate_tests() -> Row {
    match time_ok(&mut dev(&["just", "test-crates", "-p", "stilra-files"])) {
        Ok(seconds) => Row::new("just test-crates -p stilra-files", seconds, "single run"),
        Err(error) => Row::failed("just test-crates -p stilra-files", error),
    }
}
