//! Compositor events bucketed by the trace merge for the analyzers (Python `attribution`).

use crate::json::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A bucketed event, shared by every bucket it falls in (Python keeps one dict per event).
pub type Event = Rc<Value>;

/// Event lists by bucket name (`"repaint"`, `"diagnosis"`, `"memory"`, `"flow"`,
/// `"gpu_clients"` or an event name such as `"surface-commit"`), plus `analyzer` events by name.
#[derive(Default, Debug)]
pub struct Events {
    buckets: HashMap<String, Vec<Event>>,
    pub analyzer: Analyzer,
}

/// Python `events["analyzer_events"]`: registered analyzer kinds by event name.
#[derive(Default, Debug)]
pub struct Analyzer {
    buckets: HashMap<String, Vec<Event>>,
}

impl Analyzer {
    /// Python `events.get(name, ())`.
    pub fn get(&self, name: &str) -> &[Event] {
        self.buckets.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn push(&mut self, name: &str, event: Event) {
        self.buckets.entry(name.to_owned()).or_default().push(event);
    }
}

impl Events {
    /// Python `events.get(name, ())`.
    pub fn get(&self, name: &str) -> &[Event] {
        self.buckets.get(name).map_or(&[], Vec::as_slice)
    }

    pub fn push(&mut self, name: &str, event: Event) {
        self.buckets.entry(name.to_owned()).or_default().push(event);
    }

    /// Python `name in events` (a bucket that received at least one event).
    pub fn has(&self, name: &str) -> bool {
        self.buckets.contains_key(name)
    }
}

/// Applied commit generations per surface (`surface-applied` arg0 → set of arg1), keeping the
/// first-seen surface order like the Python dict.
#[derive(Default, Debug)]
pub struct Applied {
    order: Vec<i64>,
    sets: HashMap<i64, HashSet<i64>>,
}

impl Applied {
    pub fn add(&mut self, surface: i64, commit: i64) {
        self.sets
            .entry(surface)
            .or_insert_with(|| {
                self.order.push(surface);
                HashSet::new()
            })
            .insert(commit);
    }

    /// Surfaces in first-seen order.
    pub fn surfaces(&self) -> impl Iterator<Item = i64> + '_ {
        self.order.iter().copied()
    }

    /// Python `len(applied.get(surface, ()))`.
    pub fn count(&self, surface: i64) -> usize {
        self.sets.get(&surface).map_or(0, HashSet::len)
    }
}
