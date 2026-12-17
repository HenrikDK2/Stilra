//! A finished batch directory (`design.json` plus `run-NNN/`) as per-run metric values.

use super::analyze::Obs;
use super::hits::{self, Source, Tallies};
use super::metrics::{metrics, value};
use super::pair::Blocks;
use crate::common::Result;
use crate::common::json::Json;
use crate::stress_compare::{Rows, first_capture};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Per switch: total `opt!` entries over runs where it was on, and the source file.
pub type Hits = BTreeMap<String, (f64, String)>;

pub(super) fn hits(capture: &Path, on: &[String]) -> (bool, Hits) {
    let (source, tallies) = super::hits::read(capture);
    let map = tallies
        .into_iter()
        .filter(|(name, _)| on.contains(name))
        .map(|(name, t)| (name, (t.on, t.file)))
        .collect();
    (source == Source::Counted, map)
}

/// One finished run: switch states, center flag, ABBA block, metric values by (process, key).
pub struct Finished {
    pub on: Vec<bool>,
    pub center: bool,
    pub pair: Option<(usize, usize)>,
    pub values: BTreeMap<(&'static str, &'static str), f64>,
    /// wm input lag p95 ms per phase.
    pub phase_lag: BTreeMap<String, f64>,
}

/// A planned run that left no capture.
pub struct Failed {
    pub dir: PathBuf,
    pub run: usize,
    /// `failure_kind` of the run's manifest record or design row, when known.
    pub kind: Option<String>,
}

pub struct Batch {
    pub names: Vec<String>,
    pub kind: String,
    pub metric: String,
    pub planned: usize,
    pub runs: Vec<Finished>,
    pub hits: Hits,
    pub counters: bool,
    pub folded: Option<usize>,
    /// Planned runs that left no capture.
    pub failed: Vec<Failed>,
    /// Per-switch entry counts with the switch on and off.
    pub tallies: Tallies,
    /// Captures whose `profiler.json` could not give counters, by run label.
    pub uncounted: Vec<(String, Source)>,
    /// Wall seconds per planned run (label, seconds) where recorded.
    pub times: Vec<(String, Option<f64>)>,
    /// Budget record written by the adaptive stage: target SE (fraction), max runs, elapsed s.
    pub budget: Option<(f64, usize, f64)>,
}

pub fn load(dir: &Path, metric: Option<&str>) -> Result<Batch> {
    read_dir(dir, metric)
}

/// Phases of the capture with a wm lag p95: phase name to ms.
fn phase_lags(data: &Rows) -> BTreeMap<String, f64> {
    data.iter()
        .filter(|((process, phase), _)| process == "wm" && phase != "all")
        .filter_map(|((_, phase), m)| Some((phase.clone(), *m.get("lag_p95_ms")?)))
        .collect()
}

fn read_dir(dir: &Path, metric: Option<&str>) -> Result<Batch> {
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
    let budget = design.get("budget");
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
        tallies: Tallies::new(),
        uncounted: Vec::new(),
        times: Vec::new(),
        folded: design.get("foldover_from").as_f64().map(|n| n as usize),
        budget: budget.get("target_se").as_f64().map(|t| {
            (
                t,
                budget.get("max_runs").as_f64().unwrap_or(0.0) as usize,
                budget.get("elapsed_s").as_f64().unwrap_or(0.0),
            )
        }),
        names,
    };
    for (i, row) in rows.iter().enumerate() {
        let on: Vec<bool> = row
            .get("on")
            .items()
            .iter()
            .map(|v| v.as_bool() == Some(true))
            .collect();
        let pair = match row.get("pair").items() {
            [s, b] => s
                .as_f64()
                .zip(b.as_f64())
                .map(|(s, b)| (s as usize, b as usize)),
            _ => None,
        };
        let label = format!("run-{:03}", i + 1);
        batch
            .times
            .push((label.clone(), row.get("seconds").as_f64()));
        let Ok(Some((path, mut data))) = first_capture(&dir.join(&label)) else {
            batch.failed.push(Failed {
                dir: dir.to_owned(),
                run: i + 1,
                kind: failure_kind(dir, i + 1, row),
            });
            continue;
        };
        super::metrics::add_steady(&mut data, &path);
        super::gauges::add_gauges(&mut data, &path);
        super::vram::add(&mut data, &path);
        super::owner::add(&mut data, &path);
        super::contend::add(&mut data);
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
        let (source, tallies) = hits::read(&path);
        if source != Source::Counted {
            batch.uncounted.push((label, source));
        }
        hits::merge(&mut batch.tallies, tallies);
        batch.runs.push(Finished {
            phase_lag: phase_lags(&data),
            on,
            center: row.get("center").as_bool() == Some(true),
            pair,
            values,
        });
    }
    Ok(batch)
}

/// Add the per-switch on-side counts of `from` into `into`.
pub fn hits_merge(into: &mut Hits, from: Hits) {
    for (name, (count, file)) in from {
        into.entry(name).or_insert((0.0, file)).0 += count;
    }
}

/// Screening runs (the factorial design, not ABBA blocks) with a positive value for the metric.
pub fn observations(batch: &Batch, process: &'static str, key: &'static str) -> Vec<Obs> {
    batch
        .runs
        .iter()
        .filter(|r| r.pair.is_none())
        .filter_map(|r| {
            r.values
                .get(&(process, key))
                .filter(|v| **v > 0.0 && v.is_finite())
                .map(|v| Obs {
                    on: r.on.clone(),
                    center: r.center,
                    value: *v,
                })
        })
        .collect()
}

/// The ABBA blocks of a metric.
pub fn blocks(batch: &Batch, process: &'static str, key: &'static str) -> Blocks {
    let mut blocks = Blocks::default();
    for run in &batch.runs {
        if let (Some(pair), Some(v)) = (run.pair, run.values.get(&(process, key))) {
            blocks.add(pair, run.on.get(pair.0) == Some(&true), *v);
        }
    }
    blocks
}

/// The `failure_kind` a run left in its design row (set when the batch adopted it) or, for a
/// single results directory, in its `manifest.json` record.
fn failure_kind(dir: &Path, run: usize, row: &Json) -> Option<String> {
    if let Some(kind) = row.get("failure_kind").as_str() {
        return Some(kind.to_owned());
    }
    let text = fs::read_to_string(dir.join("manifest.json")).ok()?;
    let manifest = Json::parse(&text).ok()?;
    let record = manifest
        .get("runs")
        .items()
        .iter()
        .find(|r| r.get("index").as_f64() == Some(run as f64))?;
    record.get("failure_kind").as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::hits;

    #[test]
    fn startup_entries_count_as_hits() {
        let dir = std::env::temp_dir().join(format!("batch-hits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = r#"{"opt_switches":[{"name":"a","file":"x.rs","line":1,"on":true,"hits":0,"startup":3},{"name":"b","file":"y.rs","line":2,"on":false,"hits":9,"startup":9}]}"#;
        std::fs::write(dir.join("profiler.json"), text).unwrap();
        let (present, map) = hits(&dir, &["a".into(), "b".into()]);
        assert!(present);
        assert_eq!(map["a"].0, 3.0);
        assert_eq!(map["b"].0, 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
