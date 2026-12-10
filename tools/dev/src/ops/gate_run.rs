//! Pinned stage execution for the gate: CPU pinning and logged runs.

use crate::common::repo;
use std::path::Path;
use std::process::{Command, Stdio};

pub type Cpus = Option<Vec<usize>>;

pub fn pinned(command: &[String], cpus: &Cpus) -> Command {
    let mut full = Vec::new();

    if let Some(cpus) = cpus {
        full.extend(["taskset".to_string(), "-c".to_string()]);
        full.push(super::util::format_cpu_list(cpus));
    }

    full.extend(command.iter().cloned());
    let mut process = Command::new(&full[0]);
    process.args(&full[1..]).current_dir(repo::root());

    process
}

/// Run one stage with its output in `log`; the exit code.
pub fn run_logged(mut process: Command, log: &Path) -> i32 {
    let Ok(out) = std::fs::File::create(log) else {
        return 1;
    };

    let Ok(err) = out.try_clone() else {
        return 1;
    };

    process
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .status()
        .map_or(127, |status| status.code().unwrap_or(-1))
}
