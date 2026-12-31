//! Reconstruct repaint evidence from the compositor's monotonic trace.

use crate::events::stamp;
use crate::json::Value;
use crate::num::{self, cmp};
use crate::py;
use std::cmp::Ordering;

/// Trace name → work class.
pub const WORK: &[(&str, &str)] = &[
    ("event-handler", "event-dispatch"),
    ("commit-schedule", "commit-schedule"),
    ("prepare-draw", "prepare-draw"),
    ("surface-resample", "cpu-scale"),
    ("surface-readback", "readback"),
    ("syncobj-wait", "fence-wait"),
];

fn work_kind(name: &str) -> Option<&'static str> {
    WORK.iter()
        .find(|(work, _)| *work == name)
        .map(|(_, kind)| *kind)
}

/// Start plus rounded duration, in ns.
pub(crate) fn end(event: &Value) -> i64 {
    stamp(event).saturating_add(py::round0(event["dur"].f() * 1000.0))
}

/// `first` unless `second` is greater.
fn larger(first: Value, second: Value) -> Value {
    if cmp(&second, &first) == Ordering::Greater {
        second
    } else {
        first
    }
}

fn blocking_work(
    work: &[(i64, &Value)],
    earliest: &[i64],
    start: &Value,
    stop: &Value,
) -> Option<(&'static str, Value)> {
    if start.is_null() || cmp(stop, start) != Ordering::Greater {
        return None;
    }

    let lower = work.partition_point(|(end, _)| *end <= start.i());
    let upper = earliest.partition_point(|stamp| *stamp < stop.i());
    let mut by_kind: Vec<(&'static str, Value)> = Vec::new();

    for (end, event) in work.get(lower..upper.max(lower)).unwrap_or_default() {
        let kind = work_kind(event["name"].s()).unwrap_or_default();
        let overlap = num::sub(
            &Value::Int((*end).min(stop.i())),
            &larger(start.clone(), Value::Int(stamp(event))),
        );

        match by_kind.iter_mut().find(|(seen, _)| *seen == kind) {
            Some((_, best)) if cmp(&overlap, best) == Ordering::Greater => *best = overlap,
            Some(_) => {}
            None if cmp(&overlap, &Value::Int(0)) == Ordering::Greater => {
                by_kind.push((kind, overlap))
            }
            None => {}
        }
    }

    let specific: Vec<&(&str, Value)> = by_kind
        .iter()
        .filter(|(kind, _)| *kind != "event-dispatch")
        .collect();
    let candidates: Vec<&(&str, Value)> = if specific.is_empty() {
        by_kind.iter().collect()
    } else {
        specific
    };
    let (kind, duration) = candidates
        .into_iter()
        .fold(None::<&(&str, Value)>, |best, row| match best {
            Some(best) if cmp(&row.1, &best.1) != Ordering::Greater => Some(best),
            _ => Some(row),
        })?;
    let half = num::div(&num::sub(stop, start), &Value::Int(2));

    // A tiny event near a deadline is insufficient evidence of the blocking work.
    num::ge(duration, &half).then(|| (*kind, duration.clone()))
}

/// Annotate `frames` in place with repaint evidence.
pub fn evidence(events: &[crate::events::Event], frames: &mut [Value]) {
    let mut work: Vec<(i64, &Value)> = events
        .iter()
        .map(|event| &**event)
        .filter(|event| work_kind(event["name"].s()).is_some() && event["ph"].s() == "X")
        .map(|event| (end(event), event))
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    work.sort_by_key(|(end, _)| *end);

    let mut earliest: Vec<_> = work.iter().map(|(_, event)| stamp(event)).collect();
    for i in (1..earliest.len()).rev() {
        earliest[i - 1] = earliest[i - 1].min(earliest[i]);
    }

    for frame in frames.iter_mut() {
        let cause = frame["primary_cause"].s().to_owned();

        if !cause.starts_with("unobserved") && cause != "deadline-plan" {
            continue;
        }

        let deadline = frame["repaint_deadline_ns"].clone();
        let planned = frame["target_vblank_ns"].clone();
        let presented = frame["presented_ns"].clone();
        let missed = frame["missed_vblank"].truthy();

        let wake = if frame["compose_start_ns"].truthy() {
            &frame["compose_start_ns"]
        } else {
            &frame["repaint_wake_ns"]
        };

        let start = if missed {
            deadline
        } else {
            frame["last_commit_received_ns"].clone()
        };

        let stop = if wake.truthy() {
            wake.clone()
        } else {
            frame["frame_ns"].clone()
        };

        if let Some((kind, duration)) = blocking_work(&work, &earliest, &start, &stop) {
            if !cause.starts_with("unobserved") {
                let mut causes = vec![Value::from(cause.as_str())];

                for previous in frame["contributing_causes"].items() {
                    // perf-ok: small fixed list
                    if !causes.contains(previous) {
                        causes.push(previous.clone());
                    }
                }

                frame.set("contributing_causes", causes);
            }

            frame.set("primary_cause", kind);
            frame.set("cause_span_ns", duration);
        } else if cause.starts_with("unobserved") && !missed && frame["stale_content"].truthy() {
            let age = if frame.has("content_age_ns") {
                frame["content_age_ns"].clone()
            } else {
                Value::Int(0)
            };
            frame.set("primary_cause", "stale-content");
            frame.set("cause_span_ns", age);
        } else if cause.starts_with("unobserved")
            && missed
            && planned.truthy()
            && presented.truthy()
        {
            let submitted = frame["kms_atomic"]
                .items()
                .iter()
                .filter(|row| !row["test_only"].truthy() && row["result"].s() == "ok")
                .map(|row| row["end_ns"].clone())
                .fold(None::<Value>, |best, value| {
                    Some(best.map_or(value.clone(), |best| larger(best, value)))
                });
            let submitted = submitted.unwrap_or_default();
            let gpu_done = frame["gpu_done_ns"].clone();

            if submitted.truthy() && cmp(&submitted, &planned) == Ordering::Greater {
                frame.set("primary_cause", "kms-submit-late");
                frame.set("cause_span_ns", num::sub(&submitted, &planned));
            } else if submitted.truthy()
                && gpu_done.truthy()
                && cmp(&gpu_done, &planned) != Ordering::Greater
            {
                frame.set("primary_cause", "presentation-slip");
                frame.set("cause_span_ns", num::sub(&presented, &submitted));
            }
        }
    }
}

#[cfg(test)]
mod tests;
