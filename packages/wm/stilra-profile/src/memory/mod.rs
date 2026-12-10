//! Attribute proportional resident memory to Linux mappings and trace owners (memory.py).
//!
//! The smaps parser (`mappings`) belongs to the recorder (proc.py) and is not part of the report.

mod markdown;
mod owners;
mod series;

use crate::json::{Dict, Value};
use crate::resources::gpu_memory_regions;
use crate::{num, obj};
use owners::Owners;
use series::{Series, part};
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
    parts
        .iter()
        .map(|value| part(value))
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

#[derive(Default)]
struct State {
    overall: Series,
    processes: Vec<(String, Value)>,
    /// `pid` → `(started, name)` in first-seen order.
    identities: HashMap<String, Vec<(Value, Value)>>,
    drm: Series,
}

impl State {
    fn component(&mut self, identity: &str) -> &mut Value {
        let position = match self.processes.iter().position(|(name, _)| name == identity) {
            Some(position) => position,
            None => {
                self.processes
                    .push((identity.to_owned(), obj! { "sources" => Value::Null }));
                self.processes.len() - 1
            }
        };

        &mut self.processes[position].1
    }

    fn drm(&mut self, process: &Value, identity: &str) {
        let mut regions: Vec<(String, Value)> = Vec::new();

        for ((_, _, region), size) in gpu_memory_regions(process) {
            match regions.iter_mut().find(|(name, _)| *name == region) {
                Some(row) => row.1 = num::add(&row.1, &size),
                None => regions.push((region, num::add(&Value::Int(0), &size))),
            }
        }

        for (region, size) in regions {
            let labels = [
                ("pid", process["pid"].clone()),
                ("name", process["name"].clone()),
                ("source", Value::from(format!("DRM {region}"))),
            ];
            self.drm
                .update(&format!("{identity}\u{1e}{region}"), &size, &labels);
        }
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
            ("name", &process["name"]),
            ("rollup", &process["memory_rollup_kib"]),
            ("latest_pss_kib", &process["pss_kib"]),
        ] {
            component.set(name, value.clone());
        }

        let series = sources.entry(identity.to_owned()).or_default();
        let mut seen = HashSet::new();

        for row in rows.items() {
            let (source, detail) = (&row["source"], &row["detail"]);
            let slot = key(&[source, detail]);
            seen.insert(slot.clone());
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
        }

        let stale: Vec<String> = series
            .rows
            .iter()
            .map(|row| key(&[&row["source"], &row["detail"]]))
            .filter(|slot| !seen.contains(slot))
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

        for process in sample["processes"].items() {
            let pid = part(&process["pid"]);
            let identity = key(&[&process["pid"], &process["started"]]);
            let generations = self.identities.entry(pid).or_default();

            match generations
                .iter_mut()
                .find(|(started, _)| part(started) == part(&process["started"]))
            {
                Some(row) => row.1 = process["name"].clone(),
                None => generations.push((process["started"].clone(), process["name"].clone())),
            }

            self.drm(process, &identity);

            if !process["memory_mappings"].is_null() {
                self.mappings(process, &identity, sources, &mut totals);
            }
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

    obj! {
        "overall" => state.overall.ranking(),
        "processes" => processes,
        "drm" => state.drm.ranking(),
        "owners" => ranked
            .iter()
            .filter(|row| !diagnostic(row) && row["peak"].truthy())
            .cloned()
            .collect::<Vec<_>>(),
        "diagnostics" => ranked.iter().filter(|row| diagnostic(row)).cloned().collect::<Vec<_>>(),
    }
}
