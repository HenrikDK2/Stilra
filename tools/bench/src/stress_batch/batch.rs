//! A finished batch directory (`design.json` plus `run-NNN/`) as per-run metric values.

use super::analyze::Obs;
use super::hits::{self, Source, Tallies};
use super::metrics::{Metric, all_metrics, value};
use super::pair::Blocks;
use crate::common::Result;
use crate::common::json::Json;
use crate::stress_compare::{Capture, Rows, first_capture_data};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Per switch: total `opt!` entries over runs where it was on, and the source file.
pub type Hits = BTreeMap<String, (f64, String)>;

/// One finished run: switch states, center flag, ABBA block, metric values by (process, key).
pub struct Finished {
    pub on: Vec<bool>,
    pub center: bool,
    pub one_factor: bool,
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
    let mut batch = planned(&design, metric);
    let metrics = all_metrics();
    let manifest = read_manifest(dir)?;
    let primary_runs = manifest.get("runs_requested").as_f64().unwrap_or(0.0);
    let pinned = design.get("resolved_revision").as_str().is_some();
    for (i, row) in design.get("runs").items().iter().enumerate() {
        let run = i + 1;
        let label = format!("run-{run:03}");
        batch
            .times
            .push((label.clone(), row.get("seconds").as_f64()));
        let record = manifest
            .get("runs")
            .items()
            .iter()
            .find(|record| record.get("index").as_f64() == Some(run as f64));
        let failure = run_failure(row, record).or_else(|| {
            // Adopted rounds carry their completion in the design. Earlier batches without
            // this metadata can still be read from their captures.
            let missing = record.is_none()
                && (run as f64 <= primary_runs
                    || (pinned && row.get("success").as_bool() != Some(true)));
            missing.then(|| "run completion metadata missing".into())
        });
        if let Some(reason) = failure {
            batch.failed.push(Failed {
                dir: dir.to_owned(),
                run,
                kind: Some(reason),
            });
            continue;
        }

        let loaded = first_capture_data(&dir.join(&label))
            .and_then(|capture| capture.ok_or_else(|| "no-metrics".into()))
            .and_then(|(path, capture)| batch.add(row, label, &path, capture, &metrics));
        if let Err(reason) = loaded {
            batch.failed.push(Failed {
                dir: dir.to_owned(),
                run,
                kind: Some(reason),
            });
        }
    }
    Ok(batch)
}

fn read_manifest(dir: &Path) -> Result<Json> {
    let path = dir.join("manifest.json");
    match fs::read_to_string(&path) {
        Ok(text) => Json::parse(&text).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Json::Null),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// A failed or still-running manifest record cannot turn into a completed comparison.
fn run_failure(row: &Json, record: Option<&Json>) -> Option<String> {
    for source in std::iter::once(row).chain(record) {
        if let Some(kind) = source.get("failure_kind").as_str() {
            return Some(kind.to_owned());
        }
    }

    let failed = row.get("success").as_bool() == Some(false)
        || record.is_some_and(|run| run.get("success").as_bool() != Some(true));
    failed.then(|| "run failed or incomplete".into())
}

/// The batch as its design plans it, without any run.
fn planned(design: &Json, metric: Option<&str>) -> Batch {
    let budget = design.get("budget");
    Batch {
        kind: design.get("design").as_str().unwrap_or("pb").to_owned(),
        metric: metric
            .or(design.get("metric").as_str())
            .unwrap_or("cpu-s")
            .to_owned(),
        planned: design.get("runs").items().len(),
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
        names: design
            .get("switches")
            .items()
            .iter()
            .filter_map(|n| n.as_str().map(str::to_owned))
            .collect(),
    }
}

/// The ABBA block of a design row.
fn block(row: &Json) -> Option<(usize, usize)> {
    match row.get("pair").items() {
        [s, b] => s
            .as_f64()
            .zip(b.as_f64())
            .map(|(s, b)| (s as usize, b as usize)),
        _ => None,
    }
}

impl Batch {
    /// Adds the finished run of the design's `row`: its capture at `path`, read into `data`.
    fn add(
        &mut self,
        row: &Json,
        label: String,
        path: &Path,
        capture: Capture,
        metrics: &[Metric],
    ) -> Result<()> {
        let on: Vec<bool> = row
            .get("on")
            .items()
            .iter()
            .map(Json::as_bool)
            .collect::<Option<_>>()
            .filter(|on: &Vec<_>| on.len() == self.names.len())
            .ok_or("invalid switch states for planned run")?;
        let pair = block(row);
        if pair.is_some_and(|(switch, _)| {
            switch >= on.len()
                || on
                    .iter()
                    .enumerate()
                    .any(|(index, active)| index != switch && *active)
        }) || (*row.get("pair") != Json::Null && pair.is_none())
        {
            return Err("invalid ABBA switch states for planned run".into());
        }

        let mut data = capture.rows;
        super::metrics::add_steady(&mut data, &capture.phases);
        super::gauges::add_gauges(&mut data, &capture.report);
        super::vram::add(&mut data, path, &capture.phases);
        if let Some(profiler) = &capture.profiler {
            super::owner::add(&mut data, profiler);
        }

        super::contend::add(&mut data);
        let values = metrics
            .iter()
            .copied()
            .filter_map(|(process, key, _)| Some(((process, key), value(&data, process, key)?)))
            .collect();
        let values: BTreeMap<_, _> = values;
        if values.is_empty() {
            return Err("no-metrics".into());
        }

        self.count(capture.profiler.as_ref(), label, &on);
        self.runs.push(Finished {
            phase_lag: phase_lags(&data),
            on,
            center: row.get("center").as_bool() == Some(true),
            one_factor: self.kind == "ofat",
            pair,
            values,
        });
        Ok(())
    }

    /// Adds the `opt!` entries that the capture at `path` counted.
    fn count(&mut self, profiler: Option<&Json>, label: String, on: &[bool]) {
        let (source, tallies) = hits::from_profiler(profiler);
        self.counters |= source == Source::Counted;
        for (name, active) in self.names.iter().zip(on) {
            if *active && let Some(tally) = tallies.get(name) {
                self.hits
                    .entry(name.clone())
                    .or_insert_with(|| (0.0, tally.file.clone()))
                    .0 += tally.on;
            }
        }
        if source != Source::Counted {
            self.uncounted.push((label, source));
        }
        hits::merge(&mut self.tallies, tallies);
    }
}

/// Add the per-switch on-side counts of `from` into `into`.
pub fn hits_merge(into: &mut Hits, from: Hits) {
    for (name, (count, file)) in from {
        into.entry(name).or_insert((0.0, file)).0 += count;
    }
}

/// Screening runs (the factorial design, not ABBA blocks) with a positive value for the metric.
pub fn observations<'a>(
    batch: &'a Batch,
    process: &'static str,
    key: &'static str,
) -> Vec<Obs<'a>> {
    batch
        .runs
        .iter()
        .filter(|r| r.pair.is_none())
        .filter_map(|r| {
            r.values
                .get(&(process, key))
                .filter(|v| v.is_finite())
                .map(|v| Obs {
                    on: &r.on,
                    one_factor: r.one_factor,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_and_pending_runs_are_excluded_even_when_they_left_a_capture() {
        let row = Json::parse(r#"{"on":[true]}"#).unwrap();
        let failed = Json::parse(r#"{"success":false,"failure_kind":"timeout"}"#).unwrap();
        let adopted = Json::parse(r#"{"success":false}"#).unwrap();
        let pending = Json::parse(r#"{"state":"running"}"#).unwrap();
        let succeeded = Json::parse(r#"{"success":true}"#).unwrap();
        assert_eq!(run_failure(&row, Some(&failed)).as_deref(), Some("timeout"));
        assert!(run_failure(&adopted, None).is_some());
        assert!(run_failure(&row, Some(&pending)).is_some());
        assert!(run_failure(&succeeded, Some(&pending)).is_some());
        assert!(run_failure(&row, Some(&succeeded)).is_none());
    }

    #[test]
    fn startup_entries_count_as_hits() {
        let text = r#"{"opt_switches":[{"name":"a","file":"x.rs","line":1,"on":true,"hits":0,"startup":3},{"name":"b","file":"y.rs","line":2,"on":false,"hits":9,"startup":9}]}"#;
        let mut batch = planned(&Json::parse(r#"{"switches":["a","b"]}"#).unwrap(), None);
        batch.count(
            Some(&Json::parse(text).unwrap()),
            "run-001".into(),
            &[true, true],
        );
        assert!(batch.counters);
        assert_eq!(batch.hits["a"].0, 3.0);
        assert_eq!(batch.hits["b"].0, 0.0);
        assert_eq!(batch.tallies["b"].off, 18.0);
    }
}
