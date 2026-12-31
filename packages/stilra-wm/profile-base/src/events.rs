//! Compositor events bucketed by the trace merge for the analyzers.

use crate::json::Value;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// A bucketed event, shared by every bucket it falls in.
pub type Event = Rc<Value>;

/// Event lists by bucket name (`"repaint"`, `"diagnosis"`, `"memory"`, `"flow"`,
/// `"gpu_clients"` or an event name such as `"surface-commit"`), plus `analyzer` events by name.
#[derive(Default, Debug)]
pub struct Events {
    buckets: HashMap<String, Vec<Event>>,
    pub analyzer: Analyzer,
}

/// Registered analyzer kinds by event name.
#[derive(Default, Debug)]
pub struct Analyzer {
    pub services: Vec<(String, Value)>,
    buckets: HashMap<String, Vec<Event>>,
}

impl Analyzer {
    /// Events of `name`, none when it never occurred.
    pub fn get(&self, name: &str) -> &[Event] {
        self.buckets.get(name).map_or(&[], Vec::as_slice)
    }

    #[inline]
    pub fn push(&mut self, name: &str, event: Event) {
        push_bucket(&mut self.buckets, name, event);
    }
}

/// Append to the bucket of `name`; the name is copied only when the bucket is new.
#[inline]
fn push_bucket(buckets: &mut HashMap<String, Vec<Event>>, name: &str, event: Event) {
    match buckets.get_mut(name) {
        Some(list) => list.push(event),
        None => buckets.entry(name.to_owned()).or_default().push(event),
    }
}

impl Events {
    /// Events of `name`, none when it never occurred.
    pub fn get(&self, name: &str) -> &[Event] {
        self.buckets.get(name).map_or(&[], Vec::as_slice)
    }

    #[inline]
    pub fn push(&mut self, name: &str, event: Event) {
        push_bucket(&mut self.buckets, name, event);
    }
}

/// Surfaces with a `surface-applied` commit (arg0), in first-seen order.
#[derive(Default, Debug)]
pub struct Applied {
    order: Vec<i64>,
    seen: HashSet<i64>,
}

impl Applied {
    pub fn add(&mut self, surface: i64) {
        if self.seen.insert(surface) {
            self.order.push(surface);
        }
    }

    /// Surfaces in first-seen order.
    pub fn surfaces(&self) -> impl Iterator<Item = i64> + '_ {
        self.order.iter().copied()
    }
}

/// An event's start in ns.
#[inline]
pub fn stamp(event: &Value) -> i64 {
    match event["ts"] {
        Value::Int(ns) => ns.saturating_mul(1000),
        _ => crate::py::round0(event["ts"].f() * 1000.0),
    }
}
