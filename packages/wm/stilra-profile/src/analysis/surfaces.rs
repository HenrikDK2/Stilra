//! Per-surface commit metrics and observed commit lifetime stages.

use super::{Key, distribution, key};
use crate::events::{Analyzer, Applied, Events};
use crate::json::{Dict, Value};
use crate::num::cmp;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Compositor events by kind: the merged buckets ([`Events`]) or the analyzer registrations
/// ([`Analyzer`]).
pub trait Source {
    /// Python `events.get(name, ())`.
    fn bucket(&self, name: &str) -> &[crate::events::Event];
}

impl Source for Events {
    fn bucket(&self, name: &str) -> &[crate::events::Event] {
        self.get(name)
    }
}

impl Source for Analyzer {
    fn bucket(&self, name: &str) -> &[crate::events::Event] {
        self.get(name)
    }
}

fn commit_metrics(commits: usize, latencies: Vec<Value>, duration: f64) -> Dict {
    let mut row = Dict::new();
    row.insert("commits", commits);
    row.insert(
        "commits_per_s",
        if duration != 0.0 {
            Value::Float(commits as f64 / duration)
        } else {
            Value::Null
        },
    );
    row.insert("commit_to_photon_ns", distribution(latencies));

    row
}

/// One surface's commit sequence → best observed commit-to-photon latency, in first-seen order.
#[derive(Default)]
struct Latencies {
    index: HashMap<Key, usize>,
    values: Vec<Value>,
}

/// `(surfaces, apps)` report rows.
pub fn summarize_surfaces(frames: &[Value], applied: &Applied, duration: f64) -> (Value, Value) {
    let mut surfaces: HashMap<Key, (Value, Latencies)> = HashMap::new();
    let mut app_ids: HashMap<Key, Value> = HashMap::new();

    for frame in frames {
        for surface in frame["surfaces"].items() {
            let commit = &surface["commit_sequence"];
            let id = &surface["surface_id"];

            if !surface["app_id"].is_null() {
                app_ids.insert(key(id), surface["app_id"].clone());
            }

            if commit.is_null() {
                continue;
            }

            let latency = &surface["commit_to_photon_ns"];
            let (_, row) = surfaces
                .entry(key(id))
                .or_insert_with(|| (id.clone(), Latencies::default()));

            match row.index.get(&key(commit)) {
                None => {
                    row.index.insert(key(commit), row.values.len());
                    row.values.push(latency.clone());
                }
                Some(&slot) => {
                    let prior = &row.values[slot];

                    if prior.is_null()
                        || (!latency.is_null() && cmp(latency, prior) == Ordering::Less)
                    {
                        row.values[slot] = latency.clone();
                    }
                }
            }
        }
    }

    let mut ids: Vec<Value> = surfaces.values().map(|(id, _)| id.clone()).collect();
    let known: HashSet<Key> = surfaces.keys().cloned().collect();
    ids.extend(
        applied
            .surfaces()
            .map(Value::Int)
            .filter(|id| !known.contains(&key(id))),
    );
    ids.sort_by(cmp);
    let mut apps: Vec<(Value, usize, Vec<Value>)> = Vec::new();
    let mut app_index: HashMap<Key, usize> = HashMap::new();
    let mut rows = Vec::new();

    for id in ids {
        let app = app_ids.get(&key(&id)).cloned().unwrap_or_default();
        let latencies = surfaces
            .get(&key(&id))
            .map(|(_, row)| row.values.clone())
            .unwrap_or_default();
        let commits = id.as_i64().map_or(0, |surface| applied.count(surface));
        let mut row = Dict::new();
        row.insert("app_id", app.clone());
        row.insert("surface_id", id);
        row.extend(commit_metrics(commits, latencies.clone(), duration));
        rows.push(Value::Dict(row));

        if !app.is_null() {
            let slot = *app_index.entry(key(&app)).or_insert_with(|| {
                apps.push((app.clone(), 0, Vec::new()));
                apps.len() - 1
            });
            apps[slot].1 += commits;
            apps[slot].2.extend(latencies);
        }
    }

    let apps = apps
        .into_iter()
        .map(|(app, commits, latencies)| {
            let mut row = Dict::new();
            row.insert("app_id", app);
            row.extend(commit_metrics(commits, latencies, duration));
            Value::Dict(row)
        })
        .collect::<Vec<_>>();

    (Value::List(rows), Value::List(apps))
}
