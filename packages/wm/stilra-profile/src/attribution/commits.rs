//! Commit receipt, apply, readiness and presentation lookups keyed by surface (attribution.py).

use crate::analysis::{Key, Source, key};
use crate::json::Value;
use crate::num::{self, cmp};
use crate::trace::stamp;
use std::cmp::Ordering;
use std::collections::HashMap;

pub(super) type Identity = (Key, Key);

pub(super) struct CommitIndex {
    pub(super) commits: HashMap<Key, Vec<i64>>,
    pub(super) applied: HashMap<Identity, i64>,
    pub(super) ready: HashMap<Identity, i64>,
}

pub(super) fn commit_index(events: &dyn Source) -> CommitIndex {
    let mut commits: HashMap<Key, Vec<i64>> = HashMap::new();
    let mut applied = HashMap::new();
    let mut ready: HashMap<Identity, i64> = HashMap::new();

    for event in events.bucket("client-commit") {
        commits
            .entry(key(&event["args"]["arg0"]))
            .or_default()
            .push(stamp(event));
    }

    for times in commits.values_mut() {
        times.sort_unstable();
        times.dedup();
    }

    for event in events.bucket("surface-applied") {
        let args = &event["args"];

        if args["arg2"].truthy() {
            applied.insert((key(&args["arg0"]), key(&args["arg2"])), stamp(event));
        }
    }

    for event in events.bucket("buffer-ready") {
        let args = &event["args"];
        let slot = ready
            .entry((key(&args["arg0"]), key(&args["arg1"])))
            .or_insert(0);
        *slot = stamp(event).max(*slot);
    }

    CommitIndex {
        commits,
        applied,
        ready,
    }
}

/// `(surface_id, commit_received_ns)` → (presentation time, frame, surface) of the first frame
/// that showed the commit.
pub(super) fn presented_commits(frames: &[Value]) -> HashMap<Identity, (Value, &Value, &Value)> {
    let mut presented: HashMap<Identity, (Value, &Value, &Value)> = HashMap::new();

    for frame in frames {
        for surface in frame["surfaces"].items() {
            let receipt = &surface["commit_received_ns"];

            let time = if frame["presented_ns"].truthy() {
                &frame["presented_ns"]
            } else {
                &frame["composited_ns"]
            };

            if receipt.is_null() {
                continue;
            }

            let applied = &surface["commit_applied_ns"];

            if applied.is_null() || (!time.is_null() && cmp(time, applied) == Ordering::Less) {
                continue;
            }

            let identity = (key(&surface["surface_id"]), key(receipt));

            if let Some((old, _, _)) = presented.get(&identity)
                && !old.is_null()
                && (time.is_null() || num::ge(time, old))
            {
                continue;
            }

            presented.insert(identity, (time.clone(), frame, surface));
        }
    }

    presented
}
