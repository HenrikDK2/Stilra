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
use std::path::{Path, PathBuf};

/// The revision `--against-baseline` compares to.
pub(super) const REFERENCE: &str = "origin/dev";
/// 2: totals count every visit of a repeated phase. 3: compose p50. 4: the final idle phase
/// outlasts the release of client buffer pages. Earlier baselines lack evidence that a comparison
/// needs, or measured another workload.
const SCHEMA: f64 = 4.0;

pub(super) struct Stored {
    pub args: Vec<String>,
    pub profile: String,
    pub runs: Vec<Rows>,
}

/// A full commit ID is the only accepted key: no separator or `..` can reach the path.
fn valid(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

pub(super) fn directory(root: &Path, sha: &str) -> Option<PathBuf> {
    let parent = std::env::var_os("STILRA_STRESS_BASELINE_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(|| root.join(".target/stress-baseline"), PathBuf::from);
    valid(sha).then(|| parent.join(sha))
}

fn encode(sha: &str, stored: &Stored) -> String {
    let strings = |v: &[String]| Json::Arr(v.iter().cloned().map(Json::Str).collect());
    let runs = stored.runs.iter().map(|rows| {
        let cells = rows.iter().flat_map(|((process, phase), metrics)| {
            metrics.iter().map(move |(metric, value)| {
                Json::Arr(vec![
                    Json::Str(process.clone()),
                    Json::Str(phase.clone()),
                    Json::Str((*metric).into()),
                    Json::Num(*value),
                ])
            })
        });
        Json::Arr(cells.collect())
    });
    Json::Obj(vec![
        ("schema".into(), Json::Num(SCHEMA)),
        ("revision".into(), Json::Str(sha.into())),
        ("profile".into(), Json::Str(stored.profile.clone())),
        ("args".into(), strings(&stored.args)),
        ("runs".into(), Json::Arr(runs.collect())),
    ])
    .write()
}

fn decode(sha: &str, text: &str) -> Option<Stored> {
    let json = Json::parse(text).ok()?;
    if json.get("schema").as_f64() != Some(SCHEMA) || json.get("revision").as_str() != Some(sha) {
        return None;
    }
    let args = json
        .get("args")
        .items()
        .iter()
        .map(|a| a.as_str().map(str::to_owned))
        .collect::<Option<_>>()?;
    let mut runs = Vec::new();
    for run in json.get("runs").items() {
        let mut rows = Rows::new();
        for cell in run.items() {
            let [process, phase, metric, value] = cell.items() else {
                return None;
            };
            // Unknown metric names (a newer schema) are skipped, not errors.
            let Some(metric) = stress_compare::metric_key(metric.as_str()?) else {
                continue;
            };
            rows.entry((process.as_str()?.to_owned(), phase.as_str()?.to_owned()))
                .or_default()
                .insert(metric, value.as_f64()?);
        }
        runs.push(rows);
    }
    Some(Stored {
        args,
        profile: json.get("profile").as_str()?.to_owned(),
        runs,
    })
}

/// The stored baseline of `sha`, when a complete one exists.
pub(super) fn load(root: &Path, sha: &str) -> Option<Stored> {
    let text = fs::read_to_string(directory(root, sha)?.join("metrics.json")).ok()?;
    decode(sha, &text).filter(|stored| stored.runs.len() >= 2)
}

/// Write atomically: a killed run never leaves a file `load` would accept.
pub(super) fn store(root: &Path, sha: &str, stored: &Stored) -> Result<PathBuf, String> {
    let dir = directory(root, sha).ok_or("baseline needs a full commit ID")?;
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let staging = dir.join("metrics.json.partial");
    let target = dir.join("metrics.json");
    fs::write(&staging, encode(sha, stored)).map_err(|e| e.to_string())?;
    fs::rename(staging, &target).map_err(|e| e.to_string())?;
    Ok(target)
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
    rows.collect()
}

/// The head run must repeat the baseline's workload, or the comparison means nothing.
pub(super) fn check_same(stored: &Stored, args: &[String], profile: &str) -> Result<(), String> {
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
            check_same(&stored, &options.workloads[0], &options.profile).map_err(|error| {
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
            check_same(&stored, &options.workloads[0], &options.profile)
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
    if let Some(base) = base {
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
    };
    let file = store(&paths.root, revision, &stored)?;
    let kib = fs::metadata(&file).map_or(0, |m| m.len() / 1024);
    println!("stress: baseline stored at {} ({kib} KiB)", file.display());
    Ok(())
}

#[cfg(test)]
mod tests;
