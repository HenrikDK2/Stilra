//! Route each event to its consumers while merging the trace.
use super::{Export, Merged, Value};
use crate::{diag_stats, gpu_clients, repaint};
use std::rc::Rc;
/// Compositor event names with their own bucket.
const NAMED: [&str; 11] = [
    "surface-commit",
    "event-handler",
    "capture-frame",
    "profile-marker",
    "pointer-motion",
    "pointer-delivery",
    "motion-cpu",
    "compose-damage",
    "cursor-path",
    "cursor-refused",
    "shm-route",
];
const FLOW: [&str; 4] = [
    "frame-surface",
    "surface-applied",
    "surface-superseded",
    "output-frame",
];

fn repaint_event(name: &str) -> bool {
    repaint::WORK.iter().any(|(work, _)| *work == name)
        || matches!(name, "repaint-wait" | "surface-applied" | "surface-buffer")
}

impl Export<'_> {
    /// File `event` into its buckets; moves it into the last one (clones only for extra buckets).
    pub(super) fn bucket(&self, merged: &mut Merged, event: Value) {
        let name = event["name"].s();
        let compositor = self.name == "wm.trace.json";
        merged.work.observe(compositor, name, &event);
        let analyzer = compositor && self.analyzer_kinds.contains(name);
        // `None` stands for the event's own name, read back once the event is kept.
        let mut targets: Vec<Option<&'static str>> = Vec::new();

        if event["ph"].s() == "C" && name.starts_with("memory:") {
            targets.push(Some("memory"));
        }

        if compositor {
            if diag_stats::is_kind(name) && event["ph"].s() != "M" {
                targets.push(Some("diagnosis"));
            }

            if repaint_event(name) {
                targets.push(Some("repaint"));
            }

            if NAMED.contains(&name) || crate::attribution::FRAME_KINDS.contains(&name) {
                targets.push(None);
            }

            if FLOW.contains(&name) {
                targets.push(Some("flow"));
            }

            if name == "surface-applied" {
                let args = &event["args"];

                if let (Value::Int(surface), Value::Int(_)) = (&args["arg0"], &args["arg1"]) {
                    merged.applied.add(*surface);
                }
            }

            if gpu_clients::observed(&event) {
                targets.push(Some("gpu_clients"));
            }
        }

        if targets.is_empty() && !analyzer {
            return;
        }

        // One shared event per trace record, whatever the number of buckets.
        let event = Rc::new(event);

        if analyzer {
            merged
                .events
                .analyzer
                .push(event["name"].s(), Rc::clone(&event));
        }

        for target in targets {
            let target = target.unwrap_or_else(|| event["name"].s());
            merged.events.push(target, Rc::clone(&event));
        }
    }
}
