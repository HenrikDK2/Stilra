//! Reads a finished batch directory (`design.json` plus `run-NNN/`) and writes `batch.md`.

use super::alias::ambiguous;
use super::analyze::{Obs, effect, verdict};
use crate::common::Result;
use crate::common::json::Json;
use crate::stress_compare::first_capture;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// Selectable primary metrics: name, process, key, label.
pub const PRIMARY: &[(&str, &str, &str, &str)] = &[
    ("cpu-s", "wm+panel", "cpu_s", "wm+panel CPU s"),
    (
        "instructions",
        "wm+panel",
        "instructions_g",
        "wm+panel G instructions (user, perf)",
    ),
    ("cpu-per-frame", "wm", "cpu_ms_per_frame", "wm CPU ms/frame"),
    (
        "cpu-per-frame",
        "panel",
        "cpu_ms_per_frame",
        "panel CPU ms/frame",
    ),
    (
        "cpu-per-commit",
        "wm",
        "cpu_ms_per_commit",
        "wm CPU ms/commit",
    ),
    (
        "cpu-per-commit",
        "panel",
        "cpu_ms_per_commit",
        "panel CPU ms/commit",
    ),
];

/// Veto metrics, always reported.
const VETO: &[(&str, &str, &str)] = &[
    ("wm", "lag_p95_ms", "wm input lag p95 ms"),
    ("wm", "pss_mib", "wm PSS MiB"),
];

/// Per switch: total `opt!` entries over runs where it was on, and the source file.
type Hits = BTreeMap<String, (f64, String)>;

pub(super) fn hits(capture: &Path, on: &[String]) -> (bool, Hits) {
    let text = fs::read_to_string(capture.join("profiler.json")).unwrap_or_default();
    let Ok(json) = Json::parse(&text) else {
        return (false, Hits::new());
    };
    let sites = json.get("opt_switches").items();
    let mut map = Hits::new();
    for site in sites {
        let name = site.get("name").as_str().unwrap_or("").to_owned();
        let file = site.get("file").as_str().unwrap_or("").to_owned();
        let entry = map.entry(name).or_insert((0.0, file));
        if site.get("on").as_bool() == Some(true) {
            entry.0 += site.get("hits").as_f64().unwrap_or(0.0);
        }
    }
    map.retain(|name, _| on.contains(name));
    (!sites.is_empty(), map)
}

/// One finished run: switch states, center flag, metric values by (process, key).
struct Finished {
    on: Vec<bool>,
    center: bool,
    values: BTreeMap<(&'static str, &'static str), f64>,
}

struct Batch {
    names: Vec<String>,
    kind: String,
    metric: String,
    planned: usize,
    runs: Vec<Finished>,
    hits: Hits,
    counters: bool,
    folded: Option<usize>,
    /// 1-based numbers of planned runs that left no capture.
    failed: Vec<usize>,
}

pub(super) fn value(data: &crate::stress_compare::Rows, process: &str, key: &str) -> Option<f64> {
    let get = |p: &str| {
        data.get(&(p.to_owned(), "all".to_owned()))
            .and_then(|m| m.get(key))
            .copied()
    };
    if process == "wm+panel" {
        get("wm").zip(get("panel")).map(|(a, b)| a + b)
    } else {
        get(process)
    }
}

fn load(dir: &Path, metric: Option<&str>) -> Result<Batch> {
    let text =
        fs::read_to_string(dir.join("design.json")).map_err(|e| format!("design.json: {e}"))?;
    let design = Json::parse(&text)?;
    let names: Vec<String> = design
        .get("switches")
        .items()
        .iter()
        .filter_map(|n| n.as_str().map(str::to_owned))
        .collect();
    let rows = design.get("runs").items();
    let mut batch = Batch {
        kind: design.get("design").as_str().unwrap_or("pb").to_owned(),
        metric: metric
            .or(design.get("metric").as_str())
            .unwrap_or("cpu-s")
            .to_owned(),
        planned: rows.len(),
        runs: Vec::new(),
        hits: Hits::new(),
        counters: false,
        failed: Vec::new(),
        folded: design.get("foldover_from").as_f64().map(|n| n as usize),
        names,
    };
    for (i, row) in rows.iter().enumerate() {
        let on: Vec<bool> = row
            .get("on")
            .items()
            .iter()
            .map(|v| v.as_bool() == Some(true))
            .collect();
        let Ok(Some((path, data))) = first_capture(&dir.join(format!("run-{:03}", i + 1))) else {
            batch.failed.push(i + 1);
            continue;
        };
        let mut values = BTreeMap::new();
        for (process, key, _) in metrics(&batch.metric) {
            if let Some(v) = value(&data, process, key) {
                values.insert((process, key), v);
            }
        }
        let active: Vec<String> = batch
            .names
            .iter()
            .zip(&on)
            .filter(|(_, o)| **o)
            .map(|(n, _)| n.clone())
            .collect();
        let (present, map) = hits(&path, &active);
        batch.counters |= present;
        for (name, (count, file)) in map {
            batch.hits.entry(name).or_insert((0.0, file)).0 += count;
        }
        batch.runs.push(Finished {
            on,
            center: row.get("center").as_bool() == Some(true),
            values,
        });
    }
    Ok(batch)
}

fn has_primary(batch: &Batch) -> bool {
    batch
        .runs
        .iter()
        .any(|r| r.values.contains_key(&("wm+panel", "instructions_g")))
}

fn metrics(metric: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    PRIMARY
        .iter()
        .filter(|(m, ..)| *m == metric)
        .map(|(_, p, k, l)| (*p, *k, *l))
        .chain(VETO.iter().copied())
        .collect()
}

fn observations(batch: &Batch, process: &'static str, key: &'static str) -> Vec<Obs> {
    batch
        .runs
        .iter()
        .filter_map(|r| {
            r.values.get(&(process, key)).map(|v| Obs {
                on: r.on.clone(),
                center: r.center,
                value: *v,
            })
        })
        .collect()
}

/// Switch names whose main effect is confounded with an interaction above noise, per alias.
pub fn aliases(dir: &Path) -> Result<Vec<String>> {
    let batch = load(dir, None)?;
    let (process, key, _) = metrics(&batch.metric)[0];
    let found = ambiguous(&observations(&batch, process, key));
    Ok(found
        .iter()
        .map(|a| {
            let n = &batch.names;
            format!("{} with {}*{}", n[a.switch], n[a.first], n[a.second])
        })
        .collect())
}

fn table(batch: &Batch, process: &'static str, key: &'static str, label: &str) -> Vec<String> {
    let obs = observations(batch, process, key);
    let mut md = vec![
        format!("## {label}"),
        "| switch | effect | SE | effect % | verdict |".into(),
        "|---|---:|---:|---:|---|".into(),
    ];
    for (i, name) in batch.names.iter().enumerate() {
        let unused = batch.counters && batch.hits.get(name).is_none_or(|h| h.0 == 0.0);
        let Some(e) = effect(&obs, i, batch.kind == "ofat") else {
            md.push(format!("| {name} | - | - | - | no data |"));
            continue;
        };
        let word = if unused { "not exercised" } else { verdict(&e) };
        md.push(format!(
            "| {name} | {:+.3} | ±{:.3} | {:+.1}% | {word} |",
            e.effect,
            e.se,
            100.0 * e.effect / e.off_mean
        ));
    }
    md.push(String::new());
    md
}

pub fn write(dir: &Path, metric: Option<&str>) -> Result<()> {
    let mut batch = load(dir, metric)?;
    let mut note = None;
    if batch.metric == "instructions" && !has_primary(&batch) {
        note = Some(
            "perf instructions were unavailable for these runs; the report falls back to wm+panel CPU s.",
        );
        batch = load(dir, Some("cpu-s"))?;
    }
    let mut md = vec![
        format!(
            "# Switch batch: {} design, {} of {} runs finished",
            batch.kind,
            batch.runs.len(),
            batch.planned
        ),
        format!(
            "Primary metric: {}; veto: input lag p95 and PSS. Switches: {}. Effect = mean(on) - mean(off); negative is a gain. A switch counts beyond 2 SE and at least 1%.",
            batch.metric,
            batch.names.join(", ")
        ),
        String::new(),
    ];
    md.extend(super::failures::section(
        dir,
        &batch.failed,
        batch.runs.len(),
    ));
    for (process, key, label) in metrics(&batch.metric) {
        md.extend(table(&batch, process, key, label));
    }
    md.extend(note.map(str::to_owned));
    if let Some(from) = batch.folded {
        md.push(format!(
            "Foldover: runs {} to {} mirror the screen, so main effects are free of two-factor aliases.",
            from + 1,
            batch.planned
        ));
    } else if batch.kind == "pb"
        && let Some((process, key, _)) = metrics(&batch.metric).first().copied()
        && !ambiguous(&observations(&batch, process, key)).is_empty()
    {
        md.push("Aliased: a main effect is confounded with an interaction above noise; rerun with --auto-foldover.".into());
    }
    if !batch.counters {
        md.push("No hit counters in profiler.json: the stress build lacked `stilra-sys/test-switches`, so \"not exercised\" cannot be judged.".into());
    }
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (name, (_, file)) in &batch.hits {
        files.entry(file).or_default().push(name);
    }
    for (file, group) in files.iter().filter(|(_, g)| g.len() > 1) {
        md.push(format!(
            "{} share {file}: their effects can alias; rerun with --design foldover.",
            group.join(", ")
        ));
    }
    fs::write(dir.join("batch.md"), md.join("\n") + "\n").map_err(|e| e.to_string())?;
    println!("{}", md.join("\n"));
    Ok(())
}
