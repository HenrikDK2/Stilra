//! Command-line tests share the fixture code, never a repository or a process environment.

mod advisories;
mod cargo_runs;
mod cloud_env;
mod cloud_setup;
mod dev_scripts;
mod docs_sync;
mod gate_cache;
mod gate_stages;
mod harness;
mod quality_policy;
mod run_metrics;
mod support;
mod test_crates_cache;

use std::process::Command;
use support::{Repo, Run};

fn check(repo: &Repo, args: &[&str]) -> Run {
    run(
        repo,
        Command::new(env!("CARGO_BIN_EXE_stilra-dev"))
            .env_remove("STILRA_CHECK_BASE")
            .args(args),
    )
}

fn run(repo: &Repo, command: &mut Command) -> Run {
    let output = command.current_dir(&repo.dir).output().unwrap();
    Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}
