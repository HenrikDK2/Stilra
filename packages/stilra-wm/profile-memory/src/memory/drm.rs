//! Non-additive DRM observations retain process, device, client and category attribution.

mod markdown;

pub(super) use markdown::markdown;

use super::series::{Series, part};
use crate::json::Value;
use crate::{num, obj, resources};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Drm {
    series: Series,
    coverage: Vec<(String, Value)>,
    /// `coverage` position by identity.
    coverage_index: HashMap<String, usize>,
    known: HashMap<String, HashSet<String>>,
    sequence: usize,
}

fn process_key(process: &Value) -> String {
    format!("{}:{}", part(&process["pid"]), part(&process["started"]))
}

fn key(process: &Value, entry: &Value, sequence: usize) -> String {
    let fields = [
        &process["pid"],
        &process["started"],
        &entry["device"],
        &entry["client_id"],
        &entry["scope"],
        &entry["identity_scope"],
        &entry["region"],
        &entry["category"],
        &entry["device_label"],
        &entry["client_label"],
    ];
    let mut key = fields
        .iter()
        .map(|value| part(value))
        .collect::<Vec<_>>()
        .join("\u{1f}");

    if process["pid"].is_null()
        || process["started"].is_null()
        || entry["identity_scope"].s() == "unavailable"
    {
        // Writing to a `String` cannot fail.
        write!(key, "\u{1f}{}\u{1f}{sequence}", part(&entry["fd"])).unwrap_or_default();
    }

    key
}

fn labels(process: &Value, entry: &Value) -> Vec<(&'static str, Value)> {
    let mut labels: Vec<(&str, Value)> = ["pid", "started", "name"]
        .into_iter()
        .map(|field| (field, process[field].clone()))
        .collect();
    labels.extend(
        [
            "device",
            "client_id",
            "scope",
            "identity_scope",
            "region",
            "category",
            "device_label",
            "client_label",
            "fd",
        ]
        .into_iter()
        .map(|field| (field, entry[field].clone())),
    );
    labels.push((
        "source",
        format!("DRM {} {}", entry["category"].s(), entry["region"].s()).into(),
    ));
    labels.push(("basis", "driver_client_accounting".into()));
    labels.push(("unique_physical_bytes", false.into()));
    labels
}

impl Drm {
    fn observe(&mut self, process: &Value, entry: &Value, stamp: &Value, key: &str) {
        let value = &entry["bytes"];
        let previous = self.series.get(key);

        if previous.is_some_and(|row| row["last_sample_ns"] == *stamp && row["last"] == *value) {
            return;
        }

        let first = previous.map_or_else(|| value.clone(), |row| row["first"].clone());
        let old_peak = previous.map_or(Value::Null, |row| row["peak"].clone());
        let peak = if !value.is_null() && (old_peak.is_null() || num::cmp(value, &old_peak).is_gt())
        {
            value.clone()
        } else {
            old_peak
        };
        let ordered = previous.is_some_and(|row| {
            stamp.is_number()
                && row["last_sample_ns"].is_number()
                && num::cmp(stamp, &row["last_sample_ns"]).is_gt()
        });
        let growth = if ordered && !first.is_null() && !value.is_null() {
            num::sub(value, &first)
        } else {
            Value::Null
        };
        let known =
            previous.map_or(0, |row| row["observed_samples"].i()) + i64::from(!value.is_null());
        let unknown =
            previous.map_or(0, |row| row["unknown_samples"].i()) + i64::from(value.is_null());
        let partial = previous.is_some_and(|row| row["status"].s() != "complete")
            || entry["status"].s() != "complete"
            || process["gpu_fdinfo"]["status"].s() != "complete";
        let row = self.series.update(key, value, &labels(process, entry));
        row.set("peak", peak);
        row.set("growth", growth);
        row.set("observed_samples", known);
        row.set("unknown_samples", unknown);
        row.set("last_sample_ns", stamp.clone());
        row.set("raw_counters", entry["raw"].clone());
        row.set("reason", entry["reason"].clone());
        row.set("identity_reason", entry["identity_reason"].clone());
        row.set(
            "status",
            if known == 0 {
                "unavailable"
            } else if partial || unknown > 0 {
                "partial"
            } else {
                "complete"
            },
        );

        if !row.has("first_sample_ns") {
            row.set("first_sample_ns", stamp.clone());
        }

        if !value.is_null() {
            row.set("last_observed_bytes", value.clone());
            row.set("last_observed_ns", stamp.clone());
            row.set("last_observed_raw_counters", entry["raw"].clone());
        }
    }

    fn coverage(&mut self, process: &Value, stamp: &Value) {
        let identity = process_key(process);
        let position = match self.coverage_index.get(&identity) {
            Some(position) => *position,
            None => {
                self.coverage_index
                    .insert(identity.clone(), self.coverage.len());
                self.coverage.push((identity, obj! {
                    "pid" => &process["pid"], "started" => &process["started"], "name" => &process["name"],
                }));
                self.coverage.len() - 1
            }
        };
        let observed = resources::gpu_memory_coverage(process);
        let row = &mut self.coverage[position].1;
        let status = match observed["status"].s() {
            "complete" => "complete_samples",
            "partial" => "partial_samples",
            _ => "unavailable_samples",
        };
        row.set(status, row[status].i() + 1);
        row.set("sample_rows", row["sample_rows"].i() + 1);
        row.set("last_sample_ns", stamp.clone());
        row.set("latest", observed);
        row.set("latest_fdinfo", process["gpu_fdinfo"].clone());
        row.set(
            "latest_raw_memory_bytes",
            process["gpu_memory_bytes"].clone(),
        );
    }

    pub fn sample(&mut self, process: &Value, stamp: &Value) {
        self.sequence += 1;
        self.coverage(process, stamp);
        let observed = &process["gpu_fdinfo"]["observed_ns"];
        let observed = if observed.is_number() {
            observed
        } else {
            stamp
        };

        let identity = process_key(process);
        let mut current = HashSet::new();

        for entry in resources::gpu_memory_regions(process) {
            let key = key(process, &entry, self.sequence);
            self.observe(process, &entry, observed, &key);

            if !process["pid"].is_null()
                && !process["started"].is_null()
                && entry["identity_scope"].s() != "unavailable"
            {
                current.insert(key);
            }
        }

        let known = self.known.entry(identity).or_default();
        let missing: Vec<String> = known.difference(&current).cloned().collect();
        known.extend(current);

        for key in missing {
            self.unavailable(&key, observed);
        }
    }

    fn unavailable(&mut self, key: &str, stamp: &Value) {
        let Some(row) = self.series.get_mut(key) else {
            return;
        };

        if row["last_sample_ns"] == *stamp && row["last"].is_null() {
            return;
        }

        row.set("last", Value::Null);
        row.set("growth", Value::Null);
        row.set("last_sample_ns", stamp.clone());
        row.set("unknown_samples", row["unknown_samples"].i() + 1);
        row.set("raw_counters", Value::Null);
        row.set("reason", "counter_absent_or_fdinfo_unavailable");
        row.set(
            "status",
            if row["observed_samples"].i() == 0 {
                "unavailable"
            } else {
                "partial"
            },
        );
    }

    pub fn rows(&self) -> Vec<Value> {
        self.series.ranking()
    }

    pub fn coverage_rows(&self) -> Vec<Value> {
        self.coverage.iter().map(|(_, row)| row.clone()).collect()
    }
}

#[cfg(test)]
mod tests;
