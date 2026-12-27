//! Run the affected unit targets on the fast CI runner.

use super::{affected_by, changed, packages};
use crate::common::{Result, repo};
use std::collections::BTreeSet;
use std::process::Command;

pub(crate) const UNIT_FILTER: &str =
    "kind(lib) | kind(proc-macro) | kind(bin) | binary_id(stilra-wm::unit)";

fn nextest(names: &BTreeSet<String>) -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(repo::root());
    command.args([
        "nextest",
        "run",
        "--locked",
        "--no-tests=pass",
        "-E",
        UNIT_FILTER,
    ]);
    for package in names {
        command.args(["-p", package]);
    }

    command
}

pub(super) fn run(paths: &[String]) -> Result<()> {
    let (paths, _) = changed(paths).ok_or("affected: no changes found; pass paths")?;
    let names = affected_by(&paths, &packages()?);
    let Some(names) = names.filter(|names| !names.is_empty()) else {
        println!(
            "No per-crate selection (whole workspace or nothing affected): staging runs the tests."
        );
        return Ok(());
    };

    let status = nextest(&names)
        .status()
        .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("affected unit tests: nextest {status}"))
    }
}

#[cfg(test)]
mod tests;
