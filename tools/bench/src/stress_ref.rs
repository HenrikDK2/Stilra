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
mod run;
mod timing;
mod wmlog;

use crate::common::{Result, finish, repo};
use manifest::Manifest;
pub(crate) use options::validate_lane;
use options::{Baseline, Options};
use paths::Paths;
use run::run_one;
use std::fs;
use std::io;
use std::process::ExitCode;
use std::time::Instant;

#[derive(Default)]
struct Work {
    created: bool,
    cache_lease: Option<crate::lane::Lease>,
    incomplete: bool,
    /// A stored baseline already covers this commit: nothing to build or run.
    skip: bool,
    /// The `origin/dev` baseline a `--against-baseline` run compares to.
    base: Option<baseline::Stored>,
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
    work.cache_lease = cache::checkout(paths, &revision, options.lane.as_deref())?;
    if work.cache_lease.is_none() {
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

pub(crate) fn pin_batch(reference: &str) -> Result<String> {
    let stamp = format!(
        "batch-{}-{}",
        std::process::id(),
        std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .map_err(|error| error.to_string())?
            .as_nanos()
    );
    let log = repo::root().join(format!(".target/stress-batch/{stamp}.log"));
    revision::resolve_at(repo::root(), &log, &stamp, reference)
        .map_err(|error| format!("{reference}: {error}; log {}", log.display()))
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
