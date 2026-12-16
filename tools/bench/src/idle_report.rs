//! bench-idle owner-desktop tables, variance and regression limits.
//!
//! Limits live in `scripts/bench/idle_limits.json`, keyed by cargo profile, then `scenario/mode`.
//! A limit is max(mean + max(3 sd, 25 % of the mean), 1.15 x the worst run) plus a per-metric
//! floor: separate invocations drift more than runs within one, and the profiled pixels sample is
//! bimodal in HDR. `bench-idle --write-limits` rewrites them from the current runs (>= 5 runs).

use crate::common::json::Json;
use crate::common::{Result, repo};
use crate::idle_run::Run;
use std::fs;
use std::path::{Path, PathBuf};

/// Gated metric -> absolute floor added to its limit.
const BASE_SLACK: [(&str, f64); 14] = [
    ("cpu", 0.5),
    ("wakes_s", 5.0),
    ("faults_s", 20.0),
    ("ctxt_per_frame", 0.5),
    ("pixels", 2.0),
    ("rss", 10.0),
    // callback-loop: main-thread voluntary context switches per client callback cycle; strace-counted syscalls per switch.
    ("ctxt_per_cycle", 0.1),
    ("syscalls_per_ctxt", 0.5),
    // kms-frames: `gpu frame fence` wakes/s and main-thread `fence` spans per frame.
    ("fence_wakes_s", 0.5),
    ("fence_spans_per_frame", 0.05),
    // workspace-roundtrip: wm PSS growth after the trip, `pixels` PSS and parked pixels after.
    ("pss_growth", 4.0),
    ("pss_growth_ex_texture", 4.0),
    ("pixels_after", 2.0),
    ("parked_after", 2.0),
];
/// notification: daemon wakes and commits per second, wm frames and main-thread context switches per second, while
/// the countdown bar runs and while hover pauses it.
const NOTIFICATION: [(&str, f64); 4] = [
    ("daemon_wakes_s", 5.0),
    ("daemon_commits_s", 2.0),
    ("frames_s", 1.0),
    ("wm_ctxt_s", 5.0),
];
const COLUMNS: [(&str, &str, usize); 9] = [
    ("utime %", "utime", 2),
    ("stime %", "stime", 2),
    ("wakes/s", "wakes_s", 1),
    ("ctxt/s", "ctxt_s", 1),
    ("frames/s", "frames_s", 1),
    ("ctxt/frame", "ctxt_per_frame", 2),
    ("faults/s", "faults_s", 0),
    ("pixels MiB", "pixels", 1),
    ("RSS MiB", "rss", 1),
];

fn slack() -> Vec<(String, f64)> {
    let mut all: Vec<(String, f64)> = BASE_SLACK
        .iter()
        .map(|(k, v)| ((*k).to_owned(), *v))
        .collect();

    for window in ["countdown", "paused"] {
        all.extend(
            NOTIFICATION
                .iter()
                .map(|(k, v)| (format!("{window}_{k}"), *v)),
        );
    }

    all
}

pub fn limits_file() -> PathBuf {
    repo::root().join("scripts/bench/idle_limits.json")
}

#[derive(Clone, Copy)]
pub struct Summary {
    pub mean: f64,
    pub sd: f64,
    pub min: f64,
    pub max: f64,
}

pub fn spread(runs: &[Run], key: &str) -> Option<Summary> {
    let values: Vec<f64> = runs.iter().filter_map(|run| run.get(key)).collect();

    if values.is_empty() {
        return None;
    }

    let mean = values.iter().sum::<f64>() / values.len() as f64;

    let sd = if values.len() > 1 {
        (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (values.len() - 1) as f64).sqrt()
    } else {
        0.0
    };

    Some(Summary {
        mean,
        sd,
        min: values.iter().copied().fold(f64::INFINITY, f64::min),
        max: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

pub fn mean(runs: &[Run], key: &str) -> f64 {
    spread(runs, key).map_or(0.0, |s| s.mean)
}

pub fn header() -> String {
    let names: Vec<&str> = COLUMNS.iter().map(|c| c.0).collect();

    format!(
        "| scenario | {} |\n|---|{}",
        names.join(" | "),
        "---:|".repeat(COLUMNS.len())
    )
}

pub fn row(label: &str, runs: &[Run]) -> String {
    let cells: Vec<String> = COLUMNS
        .iter()
        .map(|(_, key, digits)| {
            spread(runs, key).map_or_else(
                || "-".to_owned(),
                |s| format!("{:.d$} ±{:.d$}", s.mean, s.sd, d = digits),
            )
        })
        .collect();

    format!("| {label} | {} |", cells.join(" | "))
}

fn limit(summary: &Summary, floor: f64) -> f64 {
    let room = summary.mean + (3.0 * summary.sd).max(0.25 * summary.mean);

    room.max(1.15 * summary.max) + floor
}

/// Stored limits of the whole file: {cargo profile: {scenario/mode: entry}}.
pub fn load_limits() -> Result<Json> {
    let file = limits_file();

    if !file.exists() {
        return Ok(Json::Obj(Vec::new()));
    }

    Json::parse(&fs::read_to_string(&file).map_err(|e| e.to_string())?)
}

/// Failures of `runs` against the stored limits of `label`.
pub fn check(label: &str, runs: &[Run], limits: &Json) -> Vec<String> {
    let stored = limits.get(label);

    if matches!(stored, Json::Null) {
        return vec![format!(
            "{label}: no baseline limits for this build profile (bench-idle --write-limits)"
        )];
    }

    stored
        .get("limits")
        .fields()
        .iter()
        .filter_map(|(key, bound)| {
            let (summary, bound) = (spread(runs, key)?, bound.as_f64()?);

            (summary.mean > bound)
                .then(|| format!("{label}: {key} {:.2} > {bound:.2}", summary.mean))
        })
        .collect()
}

fn round(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);

    (value * scale).round_ties_even() / scale
}

/// Limits and the baseline they came from, for `idle_limits.json`.
pub fn baseline(runs: &[Run]) -> Json {
    let (mut limits, mut base) = (Vec::new(), Vec::new());

    for (key, floor) in slack() {
        let Some(s) = spread(runs, &key) else {
            continue;
        };

        limits.push((key.clone(), Json::Num(round(limit(&s, floor), 2))));
        let fields = [
            ("mean", s.mean),
            ("sd", s.sd),
            ("min", s.min),
            ("max", s.max),
        ];
        base.push((
            key,
            Json::Obj(
                fields
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), Json::Num(round(*v, 3))))
                    .collect(),
            ),
        ));
    }

    Json::Obj(vec![
        ("limits".into(), Json::Obj(limits)),
        ("baseline".into(), Json::Obj(base)),
        ("runs".into(), Json::Num(runs.len() as f64)),
    ])
}

/// Python `json.dumps(indent=1)`: floats keep `.0`, `runs` is an integer.
pub fn pretty(value: &Json, key: &str, depth: usize) -> String {
    let pad = " ".repeat(depth + 1);
    let close = " ".repeat(depth);
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));

    match value {
        Json::Num(n) if key == "runs" => format!("{n:.0}"),
        Json::Num(n) => format!("{n:?}"),
        Json::Str(s) => quote(s),
        Json::Bool(b) => b.to_string(),
        Json::Null => "null".into(),
        Json::Arr(items) if items.is_empty() => "[]".into(),
        Json::Arr(items) => {
            let rows: Vec<String> = items
                .iter()
                .map(|v| format!("{pad}{}", pretty(v, "", depth + 1)))
                .collect();
            format!("[\n{}\n{close}]", rows.join(",\n"))
        }
        Json::Obj(fields) if fields.is_empty() => "{}".into(),
        Json::Obj(fields) => {
            let rows: Vec<String> = fields
                .iter()
                .map(|(k, v)| format!("{pad}{}: {}", quote(k), pretty(v, k, depth + 1)))
                .collect();
            format!("{{\n{}\n{close}}}", rows.join(",\n"))
        }
    }
}

/// Merge `entries` into the stored limits of `profile` and write them to `directory` (the sandbox
/// mounts the source read-only); the caller copies the file over the checked-in one.
pub fn write_limits(
    entries: Vec<(String, Json)>,
    directory: &Path,
    profile: &str,
) -> Result<PathBuf> {
    let Json::Obj(mut all) = load_limits()? else {
        return Err("idle_limits.json is not an object".into());
    };

    let index = all
        .iter()
        .position(|(name, _)| name == profile)
        .unwrap_or_else(|| {
            all.push((profile.to_owned(), Json::Obj(Vec::new())));
            all.len() - 1
        });
    let Json::Obj(rows) = &mut all[index].1 else {
        return Err("profile rows are not an object".into());
    };

    for (name, entry) in entries {
        match rows.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = entry,
            None => rows.push((name, entry)),
        }
    }

    rows.sort_by(|a, b| a.0.cmp(&b.0));
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let target = directory.join("idle_limits.json");
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    fs::write(&target, format!("{}\n", pretty(&Json::Obj(all), "", 0)))
        .map_err(|e| e.to_string())?;

    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_limits_roundtrip_byte_identical() {
        let text = fs::read_to_string(limits_file()).unwrap();

        // Python kept `min`/`max` of integer-valued metrics as ints (`0`); every number here is
        // an f64, so compare with `.0` stripped.
        let strip = |s: &str| {
            regex_lite::Regex::new(r"(\d)\.0(,?)\n")
                .unwrap()
                .replace_all(s, "$1$2\n")
                .into_owned()
        };

        let again = strip(&format!(
            "{}\n",
            pretty(&Json::parse(&text).unwrap(), "", 0)
        ));
        let text = strip(&text);
        let at = again
            .bytes()
            .zip(text.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(0);

        assert!(
            again == text,
            "first difference at {at}: {:?} vs {:?}",
            &again[at.saturating_sub(40)..(at + 40).min(again.len())],
            &text[at.saturating_sub(40)..(at + 40).min(text.len())]
        );
    }

    #[test]
    fn sample_spread_and_limit() {
        let runs: Vec<Run> = [1.0, 2.0, 3.0]
            .iter()
            .map(|v| Run {
                metrics: [("cpu".to_owned(), *v)].into(),
                ..Run::default()
            })
            .collect();
        let s = spread(&runs, "cpu").unwrap();

        assert_eq!((s.mean, s.sd, s.min, s.max), (2.0, 1.0, 1.0, 3.0));
        assert_eq!(limit(&s, 0.5), 5.5);
    }
}
