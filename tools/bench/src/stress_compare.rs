//! `stress-compare RUNDIR... -- RUNDIR...`: base against head over saved stress captures.
//!
//! Each side needs two or more runs; `judge` decides whether a metric changed. Every metric is
//! lower-is-better. Owner acceptance: total wm+panel CPU seconds gain at least 2% (quick
//! iterations), or with `--confirm` (full release run) wm and panel CPU per composed frame each
//! gain at least 2%; no input-lag regression of the whole run, no phase that lags clearly more,
//! and no PSS regression anywhere. Evidence that is too weak
//! either way, or frames that got dearer, leave it inconclusive; missing evidence is an error.

mod accept;
pub(crate) mod gpu_sim;
pub(crate) mod input_trace;
mod judge;
mod load;
mod table;

use crate::common::{Result, finish};
use accept::{Acceptance, PHASE_P95, phase_lags};
use judge::{Evidence, judge};
pub(crate) use load::Rows;
use load::capture;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
pub(crate) use table::Visits;

const USAGE: &str = "usage: stilra-bench stress-compare BASE_RUNDIR... -- HEAD_RUNDIR... [--all] [--confirm] | --noise RUNDIR... (each side needs 2+ runs)";
const METRICS: &[(&str, &str)] = &[
    ("cpu_s", "CPU s"),
    ("instructions_g", "G instructions"),
    ("cpu_ms_per_frame", "CPU ms/frame"),
    ("cpu_ms_per_commit", "CPU ms/commit"),
    ("compose_p50_ms", "compose p50 ms"),
    ("wakeups_s", "wakeups/s"),
    ("lag_p95_ms", "lag p95 ms"),
    ("lag_middle_ms", "middle phase's lag p95 ms"),
    ("lag_slow_pct", "lag over 50 ms %"),
    ("pss_mib", "PSS MiB"),
    ("scene_px", "scene px"),
    ("scale_damage_px", "scale-damage px"),
    ("visibility_px", "visibility px"),
    ("shm_rows", "SHM rows"),
];

/// Capture directories below `path`: any directory holding `stress.phases.json`.
fn captures(path: &Path, found: &mut Vec<PathBuf>, depth: usize) {
    if path.join("stress.phases.json").is_file() {
        found.push(path.to_owned());
    } else if depth < 4
        && let Ok(listing) = fs::read_dir(path)
    {
        let mut children: Vec<_> = listing
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        children.sort_unstable();
        for child in children {
            captures(&child, found, depth + 1);
        }
    }
}

fn side(paths: &[String]) -> Result<Vec<load::Rows>> {
    let mut found = Vec::new();
    for path in paths {
        captures(Path::new(path), &mut found, 0);
    }
    if found.len() < 2 {
        return Err(format!(
            "{USAGE}\nfound {} capture(s) in {paths:?}",
            found.len()
        ));
    }
    found.iter().map(|dir| capture(dir)).collect()
}

/// First capture below `dir` and its metrics; `None` when the run left no capture.
pub(crate) fn first_capture(dir: &Path) -> Result<Option<(PathBuf, Rows)>> {
    let mut found = Vec::new();
    captures(dir, &mut found, 0);
    found
        .into_iter()
        .next()
        .map(|path| capture(&path).map(|rows| (path, rows)))
        .transpose()
}

type Key = (String, String, &'static str);

/// Whether any run recorded the panel: hidden and journey workloads start none.
fn has_panel(runs: &[load::Rows]) -> bool {
    runs.iter()
        .any(|rows| rows.contains_key(&("panel".into(), "all".into())))
}

/// Every run's metrics by key. A `wm+panel` total exists only for a run that has each part, so a
/// lost process never reads as a gain.
fn samples(runs: &[load::Rows], panel: bool) -> BTreeMap<Key, Vec<f64>> {
    let parts: &[&str] = if panel { &["wm", "panel"] } else { &["wm"] };
    let mut by_key: BTreeMap<Key, Vec<f64>> = BTreeMap::new();
    for rows in runs {
        for metric in ["cpu_s", "instructions_g"] {
            let total: Option<f64> = parts
                .iter()
                .map(|p| rows.get(&((*p).to_owned(), "all".to_owned()))?.get(metric))
                .sum();
            if let Some(total) = total.filter(|total| *total > 0.0) {
                by_key
                    .entry(("wm+panel".into(), "all".into(), metric))
                    .or_default()
                    .push(total);
            }
        }
        for ((process, phase), metrics) in rows {
            for (name, value) in metrics {
                by_key
                    .entry((process.clone(), phase.clone(), name))
                    .or_default()
                    .push(*value);
            }
        }
    }
    by_key
}

/// Whole-run compositor and panel metrics of the base that some run lacks: a comparison without
/// them is not a verdict. Metrics only the head has (a newer tool) are not missing.
fn incomplete(
    base: &BTreeMap<Key, Vec<f64>>,
    head: &BTreeMap<Key, Vec<f64>>,
    (base_runs, head_runs): (usize, usize),
) -> Vec<String> {
    let own = |key: &&Key| key.1 == "all" && matches!(key.0.as_str(), "wm" | "panel" | "wm+panel");
    base.keys()
        .filter(own)
        .filter_map(|key| {
            let count = |side: &BTreeMap<Key, Vec<f64>>| side.get(key).map_or(0, Vec::len);
            let (b, h) = (count(base), count(head));
            (b < base_runs || h < head_runs).then(|| {
                format!(
                    "{} {}: {b} of {base_runs} base and {h} of {head_runs} head runs",
                    key.0,
                    label(key.2)
                )
            })
        })
        .collect()
}

/// Compared metrics: the stress table's, input-trace gauges and simulated GPU rates.
fn all_metrics() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    METRICS
        .iter()
        .chain(input_trace::METRICS)
        .chain(gpu_sim::METRICS)
}

fn label(metric: &str) -> &str {
    all_metrics()
        .find(|(key, _)| *key == metric)
        .map_or(metric, |(_, text)| text)
}

/// The compared metric `name`, as its static key.
pub(crate) fn metric_key(name: &str) -> Option<&'static str> {
    all_metrics()
        .find(|(key, _)| *key == name)
        .map(|(key, _)| *key)
}

/// The table with its verdict, and whether every run had the evidence for one.
pub(crate) struct Comparison {
    pub text: String,
    pub complete: bool,
}

impl Comparison {
    /// Print the table; a comparison with missing evidence is an error.
    pub(crate) fn finish(&self) -> Result<()> {
        println!("{}", self.text);
        if self.complete {
            Ok(())
        } else {
            Err("stress comparison lacks evidence; see the `missing:` lines".into())
        }
    }
}

pub(crate) fn compare(
    base: &[load::Rows],
    head: &[load::Rows],
    all: bool,
    confirm: bool,
) -> Comparison {
    let runs = (base.len(), head.len());
    let panel = has_panel(base) || has_panel(head);
    let (base, head) = (samples(base, panel), samples(head, panel));
    let mut acceptance = Acceptance::new(confirm, panel);
    let mut lines = vec![
        "| process | phase | metric | base | head | delta | spread | verdict |".to_owned(),
        "|---|---|---|---:|---:|---:|---:|---|".to_owned(),
    ];
    for (key, b) in &base {
        let Some(h) = head.get(key) else { continue };
        // Internal helpers (`wall_s`) and metrics that are zero on both sides carry no verdict.
        if !all_metrics().any(|(m, _)| *m == key.2) || b.iter().chain(h).all(|v| *v == 0.0) {
            continue;
        }
        let (process, phase, metric) = key;
        let j = judge(b, h);
        acceptance.add((process, phase, metric), label(metric), &j);
        let word = match (*metric == PHASE_P95, phase_lags(phase, metric, &j)) {
            (true, true) => "lags more",
            (true, false) => "-",
            (false, _) => j.word(),
        };
        let moved = word != "-" && j.evidence >= Evidence::Likely || word == "lags more";
        if all || phase == "all" || process == "wm" && moved {
            lines.push(format!(
                "| {process} | {phase} | {} | {:.3} | {:.3} | {:+.1}% | ±{:.1}% | {} |",
                label(metric),
                j.base,
                j.head,
                j.delta,
                j.spread,
                word
            ));
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "{} base vs {} head runs. Medians, lower is better. A change counts beyond 2x the larger half-IQR spread (min 1%) and a t test at 99% (`likely`: 95%).",
        runs.0, runs.1
    ));
    let (closing, complete) = acceptance.conclude(&incomplete(&base, &head, runs));
    lines.extend(closing);
    Comparison {
        text: lines.join("\n"),
        complete,
    }
}

/// `--noise RUNDIR...`: mean, standard deviation and CV of whole-run metrics over identical runs.
fn noise(paths: &[String]) -> Result<String> {
    let runs = side(paths)?;
    let by_key = samples(&runs, has_panel(&runs));
    let mut lines = vec![
        "| process | metric | runs | mean | sigma | CV |".to_owned(),
        "|---|---|---:|---:|---:|---:|".to_owned(),
    ];
    for ((process, phase, metric), values) in &by_key {
        if phase != "all" || !all_metrics().any(|(m, _)| m == metric) {
            continue;
        }
        let n = values.len() as f64;
        let mean = values.iter().sum::<f64>() / n;
        let sigma = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
        let cv = if mean > 0.0 {
            100.0 * sigma / mean
        } else {
            0.0
        };
        lines.push(format!(
            "| {process} | {} | {n} | {mean:.3} | {sigma:.3} | {cv:.1}% |",
            label(metric)
        ));
    }
    Ok(lines.join("\n"))
}

fn run_inner(args: &[String]) -> Result<()> {
    if args.first().is_some_and(|a| a == "--noise") {
        println!("{}", noise(&args[1..])?);
        return Ok(());
    }
    let all = args.iter().any(|a| a == "--all");
    let confirm = args.iter().any(|a| a == "--confirm");
    let args: Vec<String> = args
        .iter()
        .filter(|a| !matches!(a.as_str(), "--all" | "--confirm"))
        .cloned()
        .collect();
    let split = args.iter().position(|a| a == "--").ok_or(USAGE)?;
    let (base, head) = (&args[..split], &args[split + 1..]);
    compare(&side(base)?, &side(head)?, all, confirm).finish()
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}

#[cfg(test)]
mod tests;
