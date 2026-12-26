//! One shared baseline per dev commit: the compact stress metrics of `origin/dev`, stored once under
//! `.target/stress-baseline/<full sha>/metrics.json` (`STILRA_STRESS_BASELINE_DIR` overrides the
//! parent). `stress-baseline` fills it, `--against-baseline` compares a head run to it.
//!
//! Only the compared metrics are kept (a few hundred KB for three runs), never captures, so the
//! file can ride along as a CI artifact. A baseline stands for one workload: arguments and profile
//! are stored and must match the head run.

use super::options::{Baseline, Options};
use super::{paths::Paths, revision};
use crate::common::json::Json;
use crate::stress_compare::{self, Rows};
use std::fs;
mod storage;

#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use storage::{decode, encode};
use storage::{directory, load, store, usable};

/// The revision `--against-baseline` compares to.
pub(super) const REFERENCE: &str = "origin/dev";
pub(super) struct Stored {
    pub args: Vec<String>,
    pub profile: String,
    pub runs: Vec<Rows>,
    host: String,
    shape: Json,
}

/// The head run's metrics, one entry per run.
pub(super) fn head_rows(paths: &Paths, runs: usize) -> Result<Vec<Rows>, String> {
    rows_of(paths, (1..=runs).collect())
}

fn rows_of(paths: &Paths, indices: Vec<usize>) -> Result<Vec<Rows>, String> {
    if indices.len() < 2 {
        return Err(format!("{} run(s); a baseline needs 2+", indices.len()));
    }
    // A run without a capture is lost evidence: never store or compare the rest as if complete.
    let rows = indices.into_iter().map(|index| {
        let captures = paths.directory.join(format!("run-{index:03}/captures"));
        stress_compare::first_capture(&captures)?
            .map(|(_, rows)| rows)
            .ok_or_else(|| format!("run {index} left no capture below {}", captures.display()))
    });
    let rows = rows.collect::<Result<Vec<_>, _>>()?;
    if !usable(&rows) {
        return Err("each baseline comparison run needs a nonempty metric sample".into());
    }
    Ok(rows)
}

fn host() -> Result<String, String> {
    let machine = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .into_iter()
        .find_map(|path| {
            fs::read_to_string(path)
                .ok()
                .filter(|text| !text.trim().is_empty())
        })
        .ok_or("baseline requires a local machine identity")?;
    let kernel =
        fs::read_to_string("/proc/sys/kernel/osrelease").map_err(|error| error.to_string())?;
    let status = fs::read_to_string("/proc/self/status").map_err(|error| error.to_string())?;
    let affinity = status
        .lines()
        .find(|line| line.starts_with("Cpus_allowed_list:"))
        .ok_or("baseline requires the host CPU affinity")?;
    Ok(crate::common::sha256::sha256(
        format!(
            "{}\n{}\n{}\n{affinity}",
            std::env::consts::ARCH,
            machine.trim(),
            kernel.trim()
        )
        .as_bytes(),
    ))
}

fn shape(paths: &Paths, indices: impl Iterator<Item = usize>) -> Result<Json, String> {
    let mut verified = None;
    for index in indices {
        let path = paths
            .directory
            .join(format!("run-{index:03}/captures"))
            .join(crate::stress::identity::FILE);
        let text = fs::read_to_string(&path).map_err(|error| {
            format!("run {index} workload identity {}: {error}", path.display())
        })?;
        let current = Json::parse(&text)?;
        if current.fields().is_empty() {
            return Err(format!("run {index} has no effective workload shape"));
        }

        if let Some(previous) = &verified {
            check_shape(previous, &current).map_err(|error| format!("run {index}: {error}"))?;
        } else {
            verified = Some(current);
        }
    }
    verified.ok_or_else(|| "no effective workload shape found".into())
}

fn check_shape(expected: &Json, actual: &Json) -> Result<(), String> {
    if expected == actual {
        return Ok(());
    }

    Err(format!(
        "effective workload shapes differ: {} and {}",
        expected.write(),
        actual.write()
    ))
}

/// The head run must repeat the baseline's workload, or the comparison means nothing.
pub(super) fn check_same(
    stored: &Stored,
    args: &[String],
    profile: &str,
    host: &str,
) -> Result<(), String> {
    if stored.host != host {
        return Err("baseline was recorded on a different host, kernel or CPU affinity".into());
    }
    if stored.args == args && stored.profile == profile {
        return Ok(());
    }
    Err(format!(
        "baseline was recorded with args {:?} on {}; run the head with the same arguments and --profile",
        stored.args, stored.profile
    ))
}

/// Before building: `Ok(true)` when `--store-baseline` finds `revision` already stored. For
/// `--against-baseline`, load the `origin/dev` baseline into `base` (failing fast when absent).
pub(super) fn prepare(
    paths: &Paths,
    options: &Options,
    revision: &str,
    base: &mut Option<Stored>,
) -> std::io::Result<bool> {
    match options.baseline {
        Baseline::Off => Ok(false),
        Baseline::Store => {
            let Some(stored) = load(&paths.root, revision) else {
                return Ok(false);
            };

            // One baseline per commit: another workload must not pass for a stored one.
            check_same(
                &stored,
                &options.workloads[0],
                &options.profile,
                &host().map_err(std::io::Error::other)?,
            )
            .map_err(|error| {
                let kept = directory(&paths.root, revision).unwrap_or_default();
                std::io::Error::other(format!("{error}, or remove {}", kept.display()))
            })?;
            println!("stress: baseline for {revision} already stored; reusing it");
            Ok(true)
        }
        Baseline::Against => {
            let sha = revision::resolve(paths, REFERENCE)?;
            let stored = load(&paths.root, &sha).ok_or_else(|| {
                std::io::Error::other(format!(
                    "no stored baseline for {REFERENCE} {}: run `just stress-baseline {REFERENCE}` once for this commit",
                    &sha[..12]
                ))
            })?;
            check_same(
                &stored,
                &options.workloads[0],
                &options.profile,
                &host().map_err(std::io::Error::other)?,
            )
            .map_err(std::io::Error::other)?;
            println!(
                "stress: comparing to the {REFERENCE} baseline at {}",
                &sha[..12]
            );
            *base = Some(stored);
            Ok(false)
        }
    }
}

/// `--switch`: runs alternate off (odd) and on (even) in one binary; compare on against off with
/// the same table and verdicts as `--against-baseline`.
pub(super) fn switch_table(paths: &Paths, runs: usize) -> Result<(), String> {
    let off = rows_of(paths, (1..=runs).step_by(2).collect())?;
    let on = rows_of(paths, (2..=runs).step_by(2).collect())?;
    shape(paths, 1..=runs)?;
    let table = stress_compare::compare(&off, &on, false, false);
    fs::write(
        paths.directory.join("switch-compare.md"),
        format!("{}\n", table.text),
    )
    .map_err(|e| e.to_string())?;
    println!("stress: base = switches off, head = all on (same binary, alternating runs)");
    table.finish()
}

/// After the runs: store them as the baseline of `revision`, or compare them to `base`.
pub(super) fn conclude(
    paths: &Paths,
    options: &Options,
    revision: &str,
    runs: usize,
    base: Option<&Stored>,
) -> Result<(), String> {
    let rows = head_rows(paths, runs)?;
    let shape = shape(paths, 1..=runs)?;
    let host = host()?;
    if let Some(base) = base {
        check_shape(&base.shape, &shape)?;
        let table = stress_compare::compare(&base.runs, &rows, false, false);
        fs::write(
            paths.directory.join("against-baseline.md"),
            format!("{}\n", table.text),
        )
        .map_err(|e| e.to_string())?;
        return table.finish();
    }
    let stored = Stored {
        args: options.workloads[0].clone(),
        profile: options.profile.clone(),
        runs: rows,
        host,
        shape,
    };
    let file = store(&paths.root, revision, &stored)?;
    let kib = fs::metadata(&file).map_or(0, |m| m.len() / 1024);
    println!("stress: baseline stored at {} ({kib} KiB)", file.display());
    Ok(())
}

#[cfg(test)]
mod tests;
