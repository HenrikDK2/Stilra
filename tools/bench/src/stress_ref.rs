//! Repeat a selected commit's existing release stress workload in an isolated worktree.

mod artifacts;
mod command;
mod manifest;
mod options;
mod paths;
mod revision;

use crate::common::{Result, finish, repo};
use manifest::{Manifest, Run};
use options::Options;
use paths::Paths;
use std::fs;
use std::io;
use std::process::ExitCode;
use std::time::Instant;

#[derive(Default)]
struct Work {
    created: bool,
    incomplete: bool,
}

fn repeat(
    paths: &Paths,
    options: &Options,
    manifest: &mut Manifest,
    work: &mut Work,
) -> io::Result<()> {
    for index in 1..=options.runs {
        artifacts::clear_harness(paths)?;
        let name = format!("run-{index:03}");
        let directory = paths.directory.join(&name);
        fs::create_dir(&directory)?;
        let mut command = command::stress(
            &paths.worktree,
            &options.stress,
            &format!(".target/stress/{name}"),
        );
        manifest.state = "running";
        manifest.runs.push(Run::new(index, command::argv(&command)));
        manifest.write(paths)?;
        println!(
            "stress: run {index}/{}; console {}",
            options.runs,
            directory.join("console.log").display()
        );
        let started = Instant::now();
        let outcome = command::logged(&mut command, &directory.join("console.log"));
        let run = manifest
            .runs
            .last_mut()
            .ok_or_else(|| io::Error::other("missing run record"))?;
        run.seconds = started.elapsed().as_secs_f64();
        match outcome {
            Ok(status) => run.status = Some(status),
            Err(error) => run.error = Some(error.to_string()),
        }
        if !run.status.is_some_and(|status| status.success())
            && let Ok(tail) = command::failure_tail(&directory.join("console.log"))
            && !tail.is_empty()
        {
            eprintln!("stress: failed run {index} console tail:\n{tail}");
        }
        if let Err(error) = artifacts::collect(paths, run) {
            work.incomplete = true;
            return Err(io::Error::other(format!(
                "run {index} evidence copy: {error}"
            )));
        }
        let status = run.status;
        let launch_error = run.error.clone();
        manifest.write(paths)?;
        if !status.is_some_and(|status| status.success()) {
            let reason = launch_error
                .unwrap_or_else(|| status.map_or_else(|| "no status".into(), |s| s.to_string()));
            return Err(io::Error::other(format!(
                "stress run {index} failed: {reason}"
            )));
        }
        println!("stress: run {index}/{} passed", options.runs);
    }
    Ok(())
}

fn execute(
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
    println!(
        "stress: {} at {revision}; release, {} runs, private runtime umask 077",
        options.reference, options.runs
    );
    revision::add(paths, &revision)?;
    work.created = true;
    // A selected source tree must not supply a tracked target directory or symlink.
    match fs::symlink_metadata(paths.worktree.join(".target")) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
        Ok(_) => {
            return Err(io::Error::other(
                "selected revision already contains .target",
            ));
        }
    }
    repeat(paths, options, manifest, work)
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
    let archived = artifacts::archive(paths);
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
    if work.created && !work.incomplete && written.is_ok() && archived.is_ok() {
        if let Err(error) = revision::remove(paths) {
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
    if let Err(error) = execute(&mut paths, &options, &mut manifest, &mut work) {
        manifest.error = Some(error.to_string());
    }
    complete(&paths, &mut manifest, &work)
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
