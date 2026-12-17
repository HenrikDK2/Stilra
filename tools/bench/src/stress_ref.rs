//! Repeat a selected commit's existing release stress workload in an isolated worktree.

mod artifacts;
mod baseline;
mod cache;
mod command;
mod devenv;
mod failure;
mod manifest;
mod options;
mod paths;
mod revision;
mod timing;
mod wmlog;

use crate::common::{Result, finish, repo};
use manifest::{Manifest, Run};
use options::{Baseline, Options};
use paths::Paths;
use std::fs;
use std::io;
use std::process::ExitCode;
use std::time::Instant;

#[derive(Default)]
struct Work {
    created: bool,
    incomplete: bool,
    /// A stored baseline already covers this commit: nothing to build or run.
    skip: bool,
    /// The `origin/dev` baseline a `--against-baseline` run compares to.
    base: Option<baseline::Stored>,
}

fn run_one(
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

fn repeat(
    paths: &Paths,
    options: &Options,
    manifest: &mut Manifest,
    work: &mut Work,
) -> io::Result<()> {
    // A batch keeps going past a failed run (its kind is in the manifest) so one OOM does not
    // discard the rest; the first error is still reported at the end.
    // Only screening batches (`--opt` workloads) do; plain `--workloads` stops at the first failure.
    let keep_going = options.batch
        && options
            .workloads
            .iter()
            .any(|w| w.iter().any(|a| a == "--opt"));
    let mut first = None;
    // `--switch` alternates off/on so drift hits both sides alike; otherwise one workload at a time.
    let order: Vec<usize> = if options.switch.is_some() {
        (0..options.runs)
            .flat_map(|_| 0..options.workloads.len())
            .collect()
    } else {
        (0..options.workloads.len())
            .flat_map(|w| std::iter::repeat_n(w, options.runs))
            .collect()
    };
    {
        for workload_index in order {
            let outcome = run_one(paths, options, manifest, work, workload_index);
            match outcome {
                Err(error) if !keep_going || work.incomplete => return Err(error),
                Err(error) => {
                    eprintln!("stress: {error}; continuing with the next run");
                    first.get_or_insert(error);
                }
                Ok(()) => {}
            }
        }
    }
    first.map_or(Ok(()), Err)
}

fn runs_done(manifest: &Manifest) -> usize {
    manifest.runs.len()
}

fn prepare(
    paths: &mut Paths,
    options: &Options,
    manifest: &mut Manifest,
    work: &mut Work,
) -> io::Result<()> {
    manifest.write(paths)?;
    let revision = revision::resolve(paths, &options.reference)?;
    manifest.revision = Some(revision.clone());
    paths.pin(&revision)?;
    manifest.write(paths)?;
    work.skip = baseline::prepare(paths, options, &revision, &mut work.base)?;
    if work.skip {
        return Ok(());
    }
    println!(
        "stress: {} at {revision}; {}{}, {} runs, private runtime umask 077",
        options.reference,
        options.profile,
        options
            .lane
            .as_ref()
            .map_or(String::new(), |lane| format!(", lane {lane}")),
        options.runs * options.workloads.len()
    );
    if !cache::checkout(paths, &revision, options.lane.as_deref()) {
        revision::add(paths, &revision)?;
    }
    work.created = true;
    // A selected source tree must not supply a tracked target directory or symlink.
    match fs::symlink_metadata(paths.worktree.join(".target")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        // A reused entry's own `.target` was validated as an untracked directory.
        Ok(_) if paths.reused => {}
        Err(error) => return Err(error),
        Ok(_) => {
            return Err(io::Error::other(
                "selected revision already contains .target",
            ));
        }
    }
    Ok(())
}

fn complete(paths: &Paths, manifest: &mut Manifest, work: &Work) -> Result<()> {
    manifest.state = if manifest.error.is_none() {
        "complete"
    } else {
        "failed"
    };
    let written = manifest.write(paths);
    if let Err(error) = &written {
        eprintln!("stress: cannot write final manifest: {error}");
    }
    let started = Instant::now();
    let archived = artifacts::archive(paths);
    timing::record(paths, "archive", None, started, archived.is_ok());
    if let Err(error) = &archived {
        let previous = manifest
            .error
            .take()
            .map_or(String::new(), |error| format!("{error}; "));
        manifest.error = Some(format!("{previous}archive failed: {error}"));
        manifest.state = "failed";
        if let Err(error) = manifest.write(paths) {
            eprintln!("stress: cannot record archive failure: {error}");
        }
    }
    println!("stress: results {}", paths.directory.display());
    match &archived {
        Ok(()) => println!("stress: ZIP {}", paths.archive.display()),
        Err(error) => eprintln!(
            "stress: archive failed: {error}; evidence remains in {}",
            paths.directory.display()
        ),
    }
    if paths.cached {
        let started = Instant::now();
        cache::evict(paths);
        timing::record(paths, "cleanup", None, started, true);
    } else if work.created && !work.incomplete && written.is_ok() && archived.is_ok() {
        let started = Instant::now();
        let removed = revision::remove(paths);
        timing::record(paths, "cleanup", None, started, removed.is_ok());
        if let Err(error) = removed {
            eprintln!(
                "stress: worktree retained at {}: {error}",
                paths.worktree.display()
            );
        }
    } else if paths.worktree.exists() {
        eprintln!("stress: worktree retained at {}", paths.worktree.display());
    }
    written.map_err(|error| error.to_string())?;
    archived.map_err(|error| error.to_string())?;
    match &manifest.error {
        Some(error) => Err(error.clone()),
        None => Ok(()),
    }
}

fn run_inner(args: &[String]) -> Result<()> {
    let options = options::parse(args)?;
    let mut paths =
        Paths::new(repo::root(), &options.reference).map_err(|error| error.to_string())?;
    let mut manifest = Manifest::new(&options);
    let mut work = Work::default();
    let started = Instant::now();
    let prepared = prepare(&mut paths, &options, &mut manifest, &mut work);
    timing::record(&paths, "prepare", None, started, prepared.is_ok());
    let ran = prepared.and_then(|()| {
        if work.skip {
            return Ok(());
        }
        repeat(&paths, &options, &mut manifest, &mut work)
    });
    match ran {
        Err(error) => manifest.error = Some(error.to_string()),
        Ok(()) if options.switch.is_some() => {
            if let Err(error) = baseline::switch_table(&paths, runs_done(&manifest)) {
                manifest.error = Some(error);
            }
        }
        Ok(()) if !work.skip && options.baseline != Baseline::Off => {
            let revision = manifest.revision.as_deref().unwrap_or_default();
            let runs = manifest.runs.len();
            if let Err(error) =
                baseline::conclude(&paths, &options, revision, runs, work.base.as_ref())
            {
                manifest.error = Some(error);
            }
        }
        Ok(()) => {}
    }
    complete(&paths, &mut manifest, &work)
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
