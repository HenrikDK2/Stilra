//! One run of the workload: what it did, what it left behind and whether it counts.

use super::manifest::{Manifest, Run};
use super::options::Options;
use super::paths::Paths;
use super::{Work, artifacts, command, devenv, failure, revision, timing, wmlog};
use std::fs;
use std::io;
use std::time::Instant;

pub(super) fn run_one(
    paths: &Paths,
    options: &Options,
    manifest: &mut Manifest,
    work: &mut Work,
    workload_index: usize,
) -> io::Result<()> {
    artifacts::clear_logs(paths)?;
    let index = manifest.runs.len() + 1;
    let total = options.runs * options.workloads.len();
    let args = &options.workloads[workload_index];
    let name = format!("run-{index:03}");
    let directory = paths.directory.join(&name);
    fs::create_dir(&directory)?;
    let environment = devenv::script(&paths.root, &paths.worktree);
    let mut command = command::stress(
        &paths.worktree,
        args,
        &format!(".target/stress/{name}"),
        &options.profile,
        environment.as_deref(),
    );
    manifest.state = "running";
    let mut run = Run::new(index, command::argv(&command));
    run.workload = options.batch.then(|| (workload_index + 1, args.clone()));
    manifest.runs.push(run);
    manifest.write(paths)?;
    println!(
        "stress: run {index}/{total}; console {}",
        directory.join("console.log").display()
    );
    let started = Instant::now();
    let outcome = command::logged(&mut command, &directory.join("console.log"));
    let seconds = started.elapsed().as_secs_f64();
    timing::record(
        paths,
        "invoke",
        Some(index),
        started,
        outcome.as_ref().is_ok_and(|s| s.success()),
    );
    let run = manifest
        .runs
        .last_mut()
        .ok_or_else(|| io::Error::other("missing run record"))?;
    run.seconds = seconds;
    match outcome {
        Ok(status) => run.status = Some(status),
        Err(error) => run.error = Some(error.to_string()),
    }
    if run.status.is_some_and(|status| status.success()) {
        let started = Instant::now();
        let checked = revision::check(paths, manifest.revision.as_deref().unwrap_or(""));
        timing::record(
            paths,
            "verify-source",
            Some(index),
            started,
            checked.is_ok(),
        );
        if let Err(error) = checked {
            run.error = Some(error.to_string());
        }
    } else {
        command::print_failure_tail(index, "console", &directory.join("console.log"));
    }
    let started = Instant::now();
    let collected = artifacts::collect(paths, run);
    timing::record(paths, "collect", Some(index), started, collected.is_ok());
    if let Err(error) = collected {
        work.incomplete = true;
        return Err(io::Error::other(format!(
            "run {index} evidence copy: {error}"
        )));
    }
    wmlog::keep(&directory);
    run.failure_kind = failure::kind(
        run.status,
        run.error.as_deref(),
        &failure::console_tail(&directory.join("console.log")),
        run.captures,
    );
    let status = run.status;
    let launch_error = run.error.clone();
    manifest.write(paths)?;
    if launch_error.is_some() || !status.is_some_and(|status| status.success()) {
        command::print_failure_tail(index, "harness", &directory.join("bench-stress.log"));
        let reason = launch_error
            .unwrap_or_else(|| status.map_or_else(|| "no status".into(), |s| s.to_string()));
        return Err(io::Error::other(format!(
            "stress run {index} failed: {reason}"
        )));
    }
    println!("stress: run {index}/{total} passed");
    Ok(())
}
