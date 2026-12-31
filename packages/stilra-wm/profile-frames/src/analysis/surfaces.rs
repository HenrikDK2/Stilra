//! Per-surface commit metrics and observed commit lifetime stages.

use super::{Key, key};
use crate::events::{Analyzer, Applied, Events};
use crate::json::Value;
use crate::num::cmp;
use crate::obj;
use std::collections::HashMap;

/// Compositor events by kind: the merged buckets ([`Events`]) or the analyzer registrations
/// ([`Analyzer`]).
pub trait Source {
    /// Events of `name`, none when it never occurred.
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

/// `(surface_id, app_id)` rows of the surfaces that committed or were applied, by id.
pub fn surface_apps(frames: &[Value], applied: &Applied) -> Value {
    let mut ids: HashMap<Key, Value> = HashMap::new();
    let mut app_ids: HashMap<Key, Value> = HashMap::new();

    for frame in frames {
        for surface in frame["surfaces"].items() {
            let id = &surface["surface_id"];

            if !surface["app_id"].is_null() {
                app_ids.insert(key(id), surface["app_id"].clone());
            }

            if !surface["commit_sequence"].is_null() {
                ids.entry(key(id)).or_insert_with(|| id.clone());
            }
        }
    }

    for id in applied.surfaces().map(Value::Int) {
        ids.entry(key(&id)).or_insert(id);
    }

    let mut ids: Vec<Value> = ids.into_values().collect();
    // perf-ok: stable order matters (ties keep input order)
    ids.sort_by(cmp);

    Value::List(
        ids.into_iter()
            .map(|id| {
                let app = app_ids.get(&key(&id)).cloned().unwrap_or_default();
                obj! { "app_id" => app, "surface_id" => id }
            })
            .collect(),
    )
}
