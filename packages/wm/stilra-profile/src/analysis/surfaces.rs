//! Per-surface commit metrics and observed commit lifetime stages (analysis.py
//! `summarize_surfaces`, `commit_metrics`, `generations`).

use super::{Key, distribution, key};
use crate::events::{Analyzer, Applied, Events};
use crate::json::{Dict, Value};
use crate::num::cmp;
use crate::obj;
use crate::trace::stamp;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Compositor events by kind: the merged buckets ([`Events`]) or the analyzer registrations
/// ([`Analyzer`]).
type Counted = (Value, [HashSet<Key>; 5]);

pub trait Source {
    /// Python `events.get(kind)`: `None` for a bucket that never received an event.
    fn kind(&self, name: &str) -> Option<&[crate::events::Event]>;
    /// Python `events.get(name, ())`.
    fn bucket(&self, name: &str) -> &[crate::events::Event];
}

impl Source for Events {
    fn kind(&self, name: &str) -> Option<&[crate::events::Event]> {
        self.has(name).then(|| self.get(name))
    }

    fn bucket(&self, name: &str) -> &[crate::events::Event] {
        self.get(name)
    }
}

impl Source for Analyzer {
    // A missing analyzer kind falls back to the (always empty) analyzer `repaint` bucket.
    fn kind(&self, name: &str) -> Option<&[crate::events::Event]> {
        Some(self.get(name))
    }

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

const STAGES: [&str; 5] = ["wire", "queued", "superseded", "applied", "displayed"];

/// Record each `surface-xwayland` event's X11 identity under its surface.
fn xwayland_identities(events: &dyn Source, identities: &mut HashMap<Key, Dict>) {
    for event in events.bucket("surface-xwayland") {
        let args = &event["args"];

        let producer = if args["arg2"].truthy() {
            args["arg2"].clone()
        } else {
            Value::Null
        };
        let xwayland = obj! {
            "xid" => &args["arg1"],
            "producer_pid" => producer,
            "resource_owner" => &args["arg3"],
        };

        identities
            .entry(key(&args["arg0"]))
            .or_default()
            .insert("xwayland", xwayland);
    }
}

/// Count observed lifetime stages with distinct wire and applied identities.
pub fn generations(events: &dyn Source, frames: &[Value]) -> Value {
    let mut counts: HashMap<Key, (Value, [HashSet<Key>; 5])> = HashMap::new();
    let mut identities: HashMap<Key, Dict> = HashMap::new();
    let kinds = [
        "client-commit",
        "surface-queued",
        "surface-superseded",
        "surface-applied",
    ];

    for (stage, kind) in kinds.iter().enumerate() {
        let samples: Vec<&Value> = match events.kind(kind) {
            Some(samples) => samples.iter().map(|event| &**event).collect(),
            None => events
                .bucket("repaint")
                .iter()
                .map(|event| &**event)
                .filter(|event| event["name"].s() == *kind)
                .collect(),
        };

        for event in samples {
            let args = &event["args"];

            let identity = if stage == 0 {
                key(&Value::Int(stamp(event)))
            } else {
                key(&args["arg1"])
            };
            let surface = &args["arg0"];
            let entry = counts
                .entry(key(surface))
                .or_insert_with(|| (surface.clone(), Default::default()));
            entry.1[stage].insert(identity);

            if stage == 0 && args["arg1"].truthy() {
                identities
                    .entry(key(surface))
                    .or_default()
                    .insert("wayland_peer_pid", args["arg1"].clone());
            }
        }
    }

    xwayland_identities(events, &mut identities);

    for frame in frames {
        let displayed = !frame["presented_ns"].is_null() || !frame["composited_ns"].is_null();

        for surface in frame["surfaces"].items() {
            let id = &surface["surface_id"];

            for field in ["app_id", "xwayland"] {
                if !surface[field].is_null() {
                    identities
                        .entry(key(id))
                        .or_default()
                        .insert(field, surface[field].clone());
                }
            }

            if displayed {
                let entry = counts
                    .entry(key(id))
                    .or_insert_with(|| (id.clone(), Default::default()));
                entry.1[4].insert(key(&surface["commit_sequence"]));
            }
        }
    }

    let mut ordered: Vec<(Key, Counted)> = counts.into_iter().collect();
    ordered.sort_by(|a, b| cmp(&a.1.0, &b.1.0));
    let mut apps: Vec<(Value, [usize; 5])> = Vec::new();
    let mut surfaces = Vec::new();

    for (id, (surface, stages)) in ordered {
        let identity = identities.remove(&id).unwrap_or_default();
        let totals: [usize; 5] = std::array::from_fn(|index| stages[index].len());

        let app = match identity.get("app_id") {
            Some(app) if app.truthy() => app.clone(),
            _ => Value::Str(format!("surface:{}", crate::py::str_of(&surface))),
        };

        match apps.iter_mut().find(|(seen, _)| key(seen) == key(&app)) {
            Some((_, sums)) => sums
                .iter_mut()
                .zip(totals)
                .for_each(|(sum, count)| *sum += count),
            None => apps.push((app, totals)),
        }

        let mut row = identity;
        row.insert("surface_generation", surface);
        row.insert("stages", stage_dict(totals));
        surfaces.push(Value::Dict(row));
    }

    apps.sort_by(|a, b| cmp(&a.0, &b.0));
    let apps: Vec<Value> = apps
        .into_iter()
        .map(|(app, totals)| obj! { "app" => app, "stages" => stage_dict(totals) })
        .collect();

    obj! {
        "basis" => "observed trace and frame membership",
        "surfaces" => surfaces,
        "apps" => apps,
    }
}

fn stage_dict(totals: [usize; 5]) -> Dict {
    STAGES
        .iter()
        .zip(totals)
        .map(|(stage, count)| ((*stage).to_owned(), Value::from(count)))
        .collect()
}
