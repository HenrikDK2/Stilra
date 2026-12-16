//! `stress-compare RUNDIR... -- RUNDIR...`: base against head over saved stress captures.
//!
//! Each side needs two or more runs. A metric changes only beyond twice the larger half-IQR
//! spread and at least 1%, the same rule as `bench` (see `micro::report`). Every metric is
//! lower-is-better. Owner acceptance: wm and panel CPU per composed frame gain at least 2%,
//! and no input-lag p95 or PSS regression anywhere.

mod load;
mod table;

use crate::common::{Result, finish};
use crate::micro::report::{Row, Side, row};
use load::capture;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "usage: stilra-bench stress-compare BASE_RUNDIR... -- HEAD_RUNDIR... [--all] | --noise RUNDIR... (each side needs 2+ runs)";
const MIN_GAIN: f64 = 2.0;
const METRICS: &[(&str, &str)] = &[
    ("cpu_s", "CPU s"),
    ("cpu_ms_per_frame", "CPU ms/frame"),
    ("cpu_ms_per_commit", "CPU ms/commit"),
    ("wakeups_s", "wakeups/s"),
    ("lag_p95_ms", "lag p95 ms"),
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

type Key = (String, String, &'static str);

fn samples(runs: &[load::Rows]) -> BTreeMap<Key, Vec<f64>> {
    let mut by_key: BTreeMap<Key, Vec<f64>> = BTreeMap::new();
    for rows in runs {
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

fn verdict(row: &Row) -> &'static str {
    match row.verdict {
        "faster" => "gain",
        "slower" => "regression",
        _ => "neutral",
    }
}

fn label(metric: &str) -> &str {
    METRICS
        .iter()
        .find(|(key, _)| *key == metric)
        .map_or(metric, |(_, text)| text)
}

fn compare(base: &[load::Rows], head: &[load::Rows], all: bool) -> String {
    let (base, head) = (samples(base), samples(head));
    let mut lines = vec![
        "| process | phase | metric | base | head | delta | spread | verdict |".to_owned(),
        "|---|---|---|---:|---:|---:|---:|---|".to_owned(),
    ];
    let mut primary = Vec::new();
    let mut vetoes = Vec::new();
    for (key, b) in &base {
        let Some(h) = head.get(key) else { continue };
        // Internal helpers (`wall_s`) and metrics that are zero on both sides carry no verdict.
        if !METRICS.iter().any(|(m, _)| *m == key.2) || b.iter().chain(h).all(|v| *v == 0.0) {
            continue;
        }
        let side = |ns: &Vec<f64>| Side {
            iters: 1,
            ns: ns.clone(),
        };
        let r = row(key.2, &[side(b), side(h)]);
        let word = verdict(&r);
        let (process, phase, metric) = key;
        if metric == &"cpu_ms_per_frame"
            && phase == "all"
            && matches!(process.as_str(), "wm" | "panel")
        {
            primary.push((
                process.clone(),
                word == "gain" && -r.delta >= MIN_GAIN,
                r.delta,
            ));
        }
        if matches!(*metric, "lag_p95_ms" | "pss_mib") && word == "regression" {
            vetoes.push(format!(
                "{process} {phase} {} {:+.1}%",
                label(metric),
                r.delta
            ));
        }
        let shown = word != "neutral" && (process == "wm" || !phase.is_empty() && phase == "all");
        if all || phase == "all" || shown {
            lines.push(format!(
                "| {process} | {phase} | {} | {:.3} | {:.3} | {:+.1}% | ±{:.1}% | {word} |",
                label(metric),
                r.base,
                r.head,
                r.delta,
                r.spread
            ));
        }
    }
    let runs = |m: &BTreeMap<Key, Vec<f64>>| m.values().map(Vec::len).max().unwrap_or(0);
    lines.push(String::new());
    lines.push(format!(
        "{} base vs {} head runs. Medians; a change counts beyond 2x the larger half-IQR spread (min 1%). Lower is better.",
        runs(&base), runs(&head)
    ));
    let missing = primary.len() < 2;
    let accepted = !missing && primary.iter().all(|p| p.1) && vetoes.is_empty();
    for (process, ok, delta) in &primary {
        lines.push(format!(
            "primary {process} CPU/frame {delta:+.1}%: {}",
            if *ok {
                "gain >= 2%"
            } else {
                "below the 2% gain bar"
            }
        ));
    }
    lines.extend(vetoes.iter().map(|v| format!("veto: {v}")));
    lines.push(format!(
        "acceptance: {}",
        if missing {
            "unknown (wm or panel CPU/frame missing)"
        } else if accepted {
            "ACCEPT"
        } else {
            "REJECT"
        }
    ));
    lines.join("\n")
}

/// `--noise RUNDIR...`: mean, standard deviation and CV of whole-run metrics over identical runs.
fn noise(paths: &[String]) -> Result<String> {
    let by_key = samples(&side(paths)?);
    let mut lines = vec![
        "| process | metric | runs | mean | sigma | CV |".to_owned(),
        "|---|---|---:|---:|---:|---:|".to_owned(),
    ];
    for ((process, phase, metric), values) in &by_key {
        if phase != "all" || !METRICS.iter().any(|(m, _)| m == metric) {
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
    let args: Vec<String> = args.iter().filter(|a| *a != "--all").cloned().collect();
    let split = args.iter().position(|a| a == "--").ok_or(USAGE)?;
    let (base, head) = (&args[..split], &args[split + 1..]);
    println!("{}", compare(&side(base)?, &side(head)?, all));
    Ok(())
}

pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}
