//! Attribute proportional resident memory to Linux mappings and trace owners.
//!
//! The smaps parser (`mappings`) belongs to the recorder and is not part of the report.

mod drm;
mod markdown;
mod owners;
mod pss;
mod series;

use crate::json::{Dict, Value};
use crate::{num, obj};
use owners::Owners;
use series::{Series, part, write_part};
use std::collections::{HashMap, HashSet};

pub use markdown::markdown;

const FIELDS: [&str; 4] = ["mapped_kib", "rss_kib", "pss_kib", "swap_kib"];
const DIAGNOSTICS: [&str; 4] = [
    "Profiler rings reserved",
    "Profiler ring entries",
    "Vulkan heap budget",
    "Vulkan heap usage",
];

fn key(parts: &[&Value]) -> String {
    let mut out = String::new();
    write_key(&mut out, parts);

    out
}

/// [`key`] into a buffer the caller reuses row after row.
fn write_key(out: &mut String, parts: &[&Value]) {
    out.clear();

    for (index, value) in parts.iter().enumerate() {
        if index > 0 {
            out.push('\u{1f}');
        }

        write_part(out, value);
    }
}

/// Whether two values render to the same [`part`]; equal integers need no rendering.
fn same_part(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Int(left), Value::Int(right)) => left == right,
        _ => part(left) == part(right),
    }
}

#[derive(Default)]
struct State {
    overall: Series,
    baseline: Option<HashSet<String>>,
    processes: Vec<(String, Value)>,
    /// `processes` position by identity.
    process_index: HashMap<String, usize>,
    /// `pid` → `(started, name)` in first-seen order.
    identities: HashMap<String, Vec<(Value, Value)>>,
    drm: drm::Drm,
}

impl State {
    fn component(&mut self, identity: &str) -> &mut Value {
        let position = match self.process_index.get(identity) {
            Some(position) => *position,
            None => {
                self.processes
                    .push((identity.to_owned(), obj! { "sources" => Value::Null }));
                self.process_index
                    .insert(identity.to_owned(), self.processes.len() - 1);
                self.processes.len() - 1
            }
        };

        &mut self.processes[position].1
    }

    fn mappings(
        &mut self,
        process: &Value,
        identity: &str,
        sources: &mut HashMap<String, Series>,
        totals: &mut Dict,
    ) {
        let rows = &process["memory_mappings"];
        let component = self.component(identity);

        for (name, value) in [
            ("pid", &process["pid"]),
            ("process_start_ticks", &process["started"]),
            ("name", &process["name"]),
            ("rollup", &process["memory_rollup_kib"]),
            ("latest_pss_kib", &process["pss_kib"]),
        ] {
            component.set(name, value.clone());
        }

        if !sources.contains_key(identity) {
            sources.insert(identity.to_owned(), Series::default());
        }

        let Some(series) = sources.get_mut(identity) else {
            return;
        };

        // Which rows of `series` this sample maps, by position.
        let mut seen = vec![false; series.rows.len()];
        let mut slot = String::new();

        for row in rows.items() {
            let (source, detail) = (&row["source"], &row["detail"]);
            write_key(&mut slot, &[source, detail]);
            let pss = num::mul(&row["pss_kib"], &Value::Int(1024));
            let total = num::add(totals.get(source.s()).unwrap_or(&Value::Int(0)), &pss);
            totals.insert(source.s(), total);
            let labels = [
                ("source", source.clone()),
                ("detail", detail.clone()),
                ("pools", row["pools"].clone()),
            ];
            let current = series.update(&slot, &pss, &labels);

            if num::cmp(&row["pools"], &current["pools"]).is_gt() {
                current.set("pools", row["pools"].clone());
            }

            let latest: Dict = FIELDS
                .iter()
                .map(|field| ((*field).to_owned(), row[*field].clone()))
                .collect();
            current.set("latest_mapping_kib", latest);

            let peak = if current.has("peak_mapped_kib") {
                current["peak_mapped_kib"].clone()
            } else {
                Value::Int(0)
            };

            let larger = if num::cmp(&row["mapped_kib"], &peak).is_gt() {
                row["mapped_kib"].clone()
            } else {
                peak
            };
            current.set("peak_mapped_kib", larger);

            if let Some(position) = series.position(&slot) {
                seen.resize(series.rows.len(), false);
                seen[position] = true;
            }
        }

        let stale: Vec<String> = series
            .rows
            .iter()
            .zip(&seen)
            .filter(|(_, mapped)| !**mapped)
            .map(|(row, _)| key(&[&row["source"], &row["detail"]]))
            .collect();

        for slot in stale {
            let current = series.update(&slot, &Value::Int(0), &[]);
            let zeros: Dict = FIELDS
                .iter()
                .map(|field| ((*field).to_owned(), Value::Int(0)))
                .collect();
            current.set("latest_mapping_kib", zeros);
        }
    }

    fn sample(&mut self, sample: &Value, sources: &mut HashMap<String, Series>) {
        let mut totals = Dict::new();
        let mut observed = HashSet::new();
        let mut complete = !sample["processes"].items().is_empty();

        for process in sample["processes"].items() {
            let pid = part(&process["pid"]);
            let identity = key(&[&process["pid"], &process["started"]]);
            let generations = self.identities.entry(pid).or_default();

            match generations
                .iter_mut()
                .find(|(started, _)| same_part(started, &process["started"]))
            {
                Some(row) => row.1 = process["name"].clone(),
                None => generations.push((process["started"].clone(), process["name"].clone())),
            }

            self.drm.sample(process, &sample["mono_ns"]);

            if matches!(&process["memory_mappings"],Value::List(rows) if rows.iter().all(|row| row["pss_kib"].is_number()))
            {
                complete &= observed.insert(identity.clone());
                self.mappings(process, &identity, sources, &mut totals);
            } else {
                complete = false;
            }
        }

        if let Some(baseline) = &self.baseline {
            complete &= baseline.is_subset(&observed);
        } else if complete {
            self.baseline = Some(observed);
        }

        if !complete {
            for row in &mut self.overall.rows {
                row.set("last", Value::Null);
                row.set("growth", Value::Null);
            }

            return;
        }

        let mut names: Vec<String> = self
            .overall
            .rows
            .iter()
            .map(|row| row["source"].s().to_owned())
            .collect();
        names.extend(
            totals
                .keys()
                .filter(|name| {
                    self.overall
                        .get(&key(&[&Value::from(name.as_str())]))
                        .is_none()
                })
                .map(|name| name.to_string()),
        );

        for name in names {
            let value = totals.get(&name).cloned().unwrap_or(Value::Int(0));
            let source = Value::from(name);
            self.overall
                .update(&key(&[&source]), &value, &[("source", source.clone())]);
        }
    }
}

/// report.json `memory` (without `idle_budget` and `component_heaps`).
pub fn summarize(
    samples: &[Value],
    events: &[crate::events::Event],
    surfaces: &Value,
    idle_periods: &Value,
) -> Value {
    let mut state = State::default();
    let mut sources: HashMap<String, Series> = HashMap::new();

    for sample in samples {
        state.sample(sample, &mut sources);
    }

    let apps = surfaces
        .items()
        .iter()
        .map(|row| (part(&row["surface_id"]), row["app_id"].clone()))
        .collect();
    let mut owners = Owners {
        series: Series::default(),
        live: HashMap::new(),
        sampled: HashMap::new(),
        apps,
        idle: idle_periods,
    };

    for event in events {
        owners.event(event, &state.identities);
    }

    let processes: Vec<Value> = state
        .processes
        .into_iter()
        .map(|(identity, mut component)| {
            component.set(
                "sources",
                sources
                    .get(&identity)
                    .map(Series::ranking)
                    .unwrap_or_default(),
            );
            component
        })
        .collect();
    let ranked = owners.series.ranking();
    let diagnostic = |row: &Value| DIAGNOSTICS.contains(&row["source"].s());

    let mut memory = obj! {
        "overall" => state.overall.ranking(),
        "processes" => processes,
        "drm" => state.drm.rows(),
        "drm_coverage" => state.drm.coverage_rows(),
        "owners" => ranked
            .iter()
            .filter(|row| !diagnostic(row) && row["peak"].truthy())
            .cloned()
            .collect::<Vec<_>>(),
        "diagnostics" => ranked.iter().filter(|row| diagnostic(row)).cloned().collect::<Vec<_>>(),
    };
    let endpoints = pss::summarize(samples, idle_periods);
    if !endpoints.is_null() {
        memory.set("sampled_pss", endpoints);
    }
    memory
}

#[test]
fn missing_mapping_does_not_imply_release() {
    let process = |started, rows| obj! {"pid"=>2,"started"=>started,"memory_mappings"=>rows};
    let maps = crate::list![obj! {"source"=>"anon","detail"=>"x","pss_kib"=>10}];
    let samples = [
        obj! {"processes"=>vec![process(1,maps.clone())]},
        obj! {"processes"=>vec![process(1,Value::Null)]},
        obj! {"processes"=>vec![process(2,maps)]},
    ];
    let memory = summarize(&samples, &[], &Value::Null, &Value::Null);
    assert_eq!(memory["processes"][0]["process_start_ticks"].i(), 1);
    assert_eq!(memory["processes"][1]["process_start_ticks"].i(), 2);
    let partial = summarize(&samples[..2], &[], &Value::Null, &Value::Null);
    assert!(partial["overall"][0]["last"].is_null());
    assert!(partial["overall"][0]["growth"].is_null());
    assert!(memory["overall"][0]["last"].is_null());
}
