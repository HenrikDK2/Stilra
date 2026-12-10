//! A/B comparison of repeated captures with run-to-run noise (ab.py).
//!
//! `ab(baselines, candidates)` takes lists of capture directories (the repeats of each side) and
//! compares each metric as mean ± 95% CI (Welch t-test). A delta is `significant` only when the
//! Welch statistic exceeds its two-sided 5% critical value *and* the change is at least
//! `min_percent`, so noise inside a side never reads as a regression. With a single run on a side
//! the noise is unknown and the row says so instead of flagging.

mod big;
mod stats;

use crate::json::Value;
use crate::{num, obj};
use stats::{fmean, stdev};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

const SCHEMA_VERSION: i64 = 1;

/// Two-sided 5% Student t critical values for 1..30 degrees of freedom, then the normal limit.
const T_CRITICAL: [f64; 30] = [
    12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160,
    2.145, 2.131, 2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056,
    2.052, 2.048, 2.045, 2.042,
];

/// Lower is better for these; the rest are reported as `changed`.
const LOWER_IS_BETTER: [&str; 4] = [
    "frame_p99_ns",
    "miss_percent",
    "wakes_per_s",
    "wakes_without_commit_percent",
];

fn critical(df: f64) -> f64 {
    if df < 30.0 {
        T_CRITICAL[((df as i64).clamp(1, 30) - 1) as usize]
    } else {
        1.96
    }
}

/// Why one side's report could not be read (`str(error)` of the Python exception).
enum Failure {
    Reason(String),
    /// Python raised outside the handled set (ZeroDivisionError): the CLI fails.
    Fatal(io::Error),
}

fn key<'a>(dict: &'a Value, name: &str) -> Result<&'a Value, Failure> {
    dict.as_dict()
        .and_then(|found| found.get(name))
        .ok_or_else(|| Failure::Reason(crate::py::repr_str(name)))
}

fn divide(left: &Value, right: &Value) -> Result<Value, Failure> {
    if right.f() == 0.0 {
        return Err(Failure::Fatal(io::Error::other("division by zero")));
    }

    Ok(num::div(left, right))
}

/// Scalar metrics of one `report.json`, keyed `name` or `name:output`.
fn metrics(report: &Value) -> Result<BTreeMap<String, Value>, Failure> {
    let mut found = BTreeMap::new();

    for (output, row) in report["comparison_outputs"].entries() {
        let timing = &row["timing"];

        if timing["p99"].truthy() && row["frames"].truthy() {
            found.insert(format!("frame_p99_ns:{output}"), timing["p99"].clone());

            let misses = if row.has("misses") {
                row["misses"].clone()
            } else {
                Value::Int(0)
            };
            found.insert(
                format!("miss_percent:{output}"),
                divide(&num::mul(&Value::Int(100), &misses), &row["frames"])?,
            );
        }
    }

    let rate = &report["commit_rate"];

    if rate.truthy() {
        found.insert("commits_per_s".into(), key(rate, "commits_per_s")?.clone());
        found.insert("wakes_per_s".into(), key(rate, "wakes_per_s")?.clone());
        let idle = num::mul(&Value::Int(100), key(rate, "wakes_without_commit")?);
        found.insert(
            "wakes_without_commit_percent".into(),
            divide(&idle, key(rate, "wakes")?)?,
        );
    }

    Ok(found)
}

fn interval(values: &[Value]) -> Value {
    let mean = fmean(values);

    if values.len() < 2 {
        return obj! {
            "n" => values.len(),
            "mean" => mean,
            "stdev" => Value::Null,
            "ci95" => Value::Null,
        };
    }

    let deviation = stdev(values);
    let half = critical((values.len() - 1) as f64) * deviation / (values.len() as f64).sqrt();

    obj! { "n" => values.len(), "mean" => mean, "stdev" => deviation, "ci95" => half }
}

/// Welch t statistic and degrees of freedom, or `None` when a side has no spread.
fn welch(old: &[Value], new: &[Value]) -> Option<(f64, f64)> {
    if old.len() < 2 || new.len() < 2 {
        return None;
    }

    let (a, b) = (stdev(old), stdev(new));
    let (va, vb) = (a * a / old.len() as f64, b * b / new.len() as f64);

    if va + vb == 0.0 {
        return None;
    }

    let t = (fmean(new) - fmean(old)) / (va + vb).sqrt();
    let df = (va + vb) * (va + vb)
        / (va * va / (old.len() - 1) as f64 + vb * vb / (new.len() - 1) as f64);

    Some((t, df))
}

fn row(name: &str, old: &[Value], new: &[Value], min_percent: f64) -> Value {
    let (before, after) = (interval(old), interval(new));
    let (start, end) = (before["mean"].f(), after["mean"].f());
    let percent = (start != 0.0).then(|| 100.0 * (end - start) / start);
    let test = welch(old, new);
    let kind = name.split(':').next().unwrap_or(name);
    let mut result = obj! {
        "metric" => name,
        "baseline" => before,
        "candidate" => after,
        "delta_percent" => percent,
        "significant" => Value::Null,
        "verdict" => "noise unknown (need \u{2265}2 runs per side)",
    };

    let large = percent.unwrap_or(0.0).abs() >= min_percent;

    let significant = match test {
        // Identical repeats: any difference is real, none is noise.
        None if old.len().min(new.len()) >= 2 => Some(end != start && large),
        None => None,
        Some((t, df)) => {
            result.set("t", t);
            Some(t.abs() > critical(df) && large)
        }
    };

    if let Some(significant) = significant {
        result.set("significant", significant);

        let verdict = if !significant {
            "within noise"
        } else if LOWER_IS_BETTER.contains(&kind) {
            if percent.unwrap_or(0.0) > 0.0 {
                "regression"
            } else {
                "improvement"
            }
        } else {
            "changed"
        };
        result.set("verdict", verdict);
    }

    result
}

/// `side(runs)`: metric → values over the runs that have it.
fn side(runs: &[BTreeMap<String, Value>]) -> BTreeMap<String, Vec<Value>> {
    let mut found: BTreeMap<String, Vec<Value>> = BTreeMap::new();

    for run in runs {
        for (name, value) in run {
            found.entry(name.clone()).or_default().push(value.clone());
        }
    }

    found
}

fn invalid(reason: String) -> Value {
    obj! { "schema_version" => SCHEMA_VERSION, "status" => "invalid", "reasons" => vec![reason] }
}

fn read_side(paths: &[PathBuf]) -> Result<Vec<BTreeMap<String, Value>>, Failure> {
    paths
        .iter()
        .map(|path| {
            let file = crate::host::normalized(path).join("report.json");
            let bytes = std::fs::read(&file).map_err(|error| {
                Failure::Reason(crate::host::os_error(error, &file).to_string())
            })?;
            let report =
                crate::json::parse(&bytes).map_err(|error| Failure::Reason(error.to_string()))?;
            metrics(&report)
        })
        .collect()
}

/// Compare capture directories; each side is the list of its repeats.
pub fn ab(baselines: &[PathBuf], candidates: &[PathBuf], min_percent: f64) -> io::Result<Value> {
    let runs = read_side(baselines).and_then(|old| Ok((old, read_side(candidates)?)));

    match runs {
        Ok((old, new)) => Ok(compare_runs(&old, &new, min_percent)),
        Err(Failure::Reason(reason)) => Ok(invalid(reason)),
        Err(Failure::Fatal(error)) => Err(error),
    }
}

pub(crate) fn compare_runs(
    baseline_runs: &[BTreeMap<String, Value>],
    candidate_runs: &[BTreeMap<String, Value>],
    min_percent: f64,
) -> Value {
    let (old, new) = (side(baseline_runs), side(candidate_runs));
    let shared: Vec<&String> = old.keys().filter(|name| new.contains_key(*name)).collect();

    if shared.is_empty() {
        return invalid("no metric present on both sides".into());
    }

    let rows: Vec<Value> = shared
        .iter()
        .map(|name| row(name, &old[*name], &new[*name], min_percent))
        .collect();
    let regressed = rows
        .iter()
        .any(|item| item["verdict"].as_str() == Some("regression"));

    obj! {
        "schema_version" => SCHEMA_VERSION,
        "status" => if regressed { "regression" } else { "pass" },
        "runs" => obj! { "baseline" => baseline_runs.len(), "candidate" => candidate_runs.len() },
        "min_percent" => min_percent,
        "rows" => rows,
        "reasons" => Value::List(Vec::new()),
    }
}

fn cell(value: &Value) -> String {
    let mean = crate::py::general(value["mean"].f(), 4);

    if value["ci95"].is_null() {
        return format!("{mean} (n={})", crate::py::str_of(&value["n"]));
    }

    format!(
        "{mean} \u{b1} {} (n={})",
        crate::py::general(value["ci95"].f(), 2),
        crate::py::str_of(&value["n"])
    )
}

pub fn markdown(result: &Value) -> String {
    let mut lines = vec![
        "| Metric | Baseline (mean \u{b1} 95% CI) | Candidate | \u{394}% | Verdict |".to_owned(),
        "| --- | --- | --- | ---: | --- |".to_owned(),
    ];

    for item in result["rows"].items() {
        let delta = if item["delta_percent"].is_null() {
            "\u{2014}".to_owned()
        } else {
            format!("{:+.1}", item["delta_percent"].f())
        };
        lines.push(format!(
            "| {} | {} | {} | {delta} | {} |",
            item["metric"].s(),
            cell(&item["baseline"]),
            cell(&item["candidate"]),
            item["verdict"].s(),
        ));
    }

    lines.join("\n")
}
