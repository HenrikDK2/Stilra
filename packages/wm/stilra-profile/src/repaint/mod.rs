//! Reconstruct repaint evidence from the compositor's monotonic trace (repaint.py).

mod cadence;

use crate::analysis::{Key, key};
use crate::json::Value;
use crate::num::{self, cmp};
use crate::trace::stamp;
use crate::{obj, py};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub use cadence::{cadence, markdown};

/// Python `WORK`: trace name → work class.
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

/// Python `end(event)`: start plus rounded duration, in ns.
pub(crate) fn end(event: &Value) -> i64 {
    stamp(event) + py::round0(event["dur"].f() * 1000.0)
}

/// Python `max(first, second)`: `first` unless `second` is greater.
fn larger(first: Value, second: Value) -> Value {
    if cmp(&second, &first) == Ordering::Greater {
        second
    } else {
        first
    }
}

/// Python `min(first, second)`: `first` unless `second` is smaller.
fn smaller(first: Value, second: Value) -> Value {
    if cmp(&second, &first) == Ordering::Less {
        second
    } else {
        first
    }
}

fn blocking_work(
    work: &[(i64, &Value)],
    start: &Value,
    stop: &Value,
) -> Option<(&'static str, Value)> {
    if start.is_null() || cmp(stop, start) != Ordering::Greater {
        return None;
    }

    let limit = num::add(stop, &Value::Int(1));
    let lower = work.partition_point(|(end, _)| cmp(&Value::Int(*end), start) == Ordering::Less);
    let upper = work.partition_point(|(end, _)| cmp(&Value::Int(*end), &limit) == Ordering::Less);
    let mut by_kind: Vec<(&'static str, Value)> = Vec::new();

    for (end, event) in work.get(lower..upper.max(lower)).unwrap_or_default() {
        let kind = work_kind(event["name"].s()).unwrap_or_default();
        let overlap = num::sub(
            &Value::Int(*end),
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
    work.sort_by_key(|(end, _)| *end);

    for frame in frames.iter_mut() {
        let cause = frame["primary_cause"].s().to_owned();

        if cause != "unobserved" && cause != "deadline-plan" {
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

        if let Some((kind, duration)) = blocking_work(&work, &start, &stop) {
            if cause != "unobserved" {
                let mut causes = vec![Value::from(cause.as_str())];

                for previous in frame["contributing_causes"].items() {
                    if !causes.contains(previous) {
                        causes.push(previous.clone());
                    }
                }

                frame.set("contributing_causes", causes);
            }

            frame.set("primary_cause", kind);
            frame.set("cause_span_ns", duration);
        } else if cause == "unobserved" && !missed && frame["stale_content"].truthy() {
            let age = if frame.has("content_age_ns") {
                frame["content_age_ns"].clone()
            } else {
                Value::Int(0)
            };
            frame.set("primary_cause", "stale-content");
            frame.set("cause_span_ns", age);
        } else if cause == "unobserved" && missed && planned.truthy() && presented.truthy() {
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

/// `arg1` four-character code (`int.to_bytes(4, "little").decode("ascii", "replace")`).
fn fourcc(code: &Value) -> String {
    let code = code.as_i128().unwrap_or(0);
    (0..4)
        .map(|byte| ((code >> (8 * byte)) & 0xff) as u8)
        .map(|byte| {
            if byte < 0x80 {
                byte as char
            } else {
                '\u{fffd}'
            }
        })
        .collect()
}

/// Longest CPU resample / readback per kind, with the buffer it worked on.
pub fn surface_paths(events: &[crate::events::Event]) -> Value {
    // TODO dedupe: gpu_clients::buffer_info (only `format` and `modifier` are read here).
    let mut buffers: HashMap<Key, (Value, Value)> = HashMap::new();
    let mut readbacks: HashSet<Key> = HashSet::new();
    let mut longest: Vec<(&str, Value)> = Vec::new();

    for event in events {
        let (name, args) = (event["name"].s(), &event["args"]);
        let surface = &args["arg0"];

        match name {
            "surface-applied" => {
                readbacks.remove(&key(surface));
            }
            "surface-buffer" => {
                let packed = args["arg1"].as_i128().unwrap_or(0);
                buffers.insert(
                    key(surface),
                    (
                        Value::Str(fourcc(&Value::from(packed >> 32))),
                        args["arg2"].clone(),
                    ),
                );
            }
            "surface-resample" | "surface-readback" if event["ph"].s() == "X" => {
                let mut buffer = buffers.get(&key(surface)).cloned().unwrap_or_default();

                let (path, reason) = if name == "surface-readback" {
                    readbacks.insert(key(surface));

                    if args["arg1"].truthy() {
                        buffer = (Value::Str(fourcc(&args["arg1"])), args["arg2"].clone());
                    }

                    let reason = if args["arg3"] == Value::Int(1) {
                        "no CPU mapping"
                    } else {
                        "host-copy import"
                    };
                    ("readback", reason)
                } else {
                    let path = if readbacks.contains(&key(surface)) {
                        "readback+cpu-scale"
                    } else {
                        "cpu-scale"
                    };
                    (path, "CPU resample to physical placement")
                };
                let duration = end(event) - stamp(event);
                let row = obj! {
                    "path" => path,
                    "surface" => surface,
                    "reason" => reason,
                    "format" => buffer.0,
                    "modifier" => buffer.1,
                    "duration_ns" => duration,
                };

                match longest.iter_mut().find(|(seen, _)| *seen == name) {
                    Some((_, best)) if duration > best["duration_ns"].i() => *best = row,
                    Some(_) => {}
                    None if duration > 0 => longest.push((name, row)),
                    None => {}
                }
            }
            _ => {}
        }
    }

    Value::List(longest.into_iter().map(|(_, row)| row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list;

    fn missed(kms_end: i64, gpu_done: i64) -> Value {
        obj! {
            "primary_cause" => "unobserved",
            "missed_vblank" => true,
            "repaint_deadline_ns" => 1000,
            "repaint_wake_ns" => 2000,
            "frame_ns" => 2000,
            "target_vblank_ns" => 5000,
            "presented_ns" => 9000,
            "gpu_done_ns" => gpu_done,
            "kms_atomic" => list![
                obj! { "test_only" => true, "result" => "ok", "end_ns" => 99999 },
                obj! { "test_only" => false, "result" => "ok", "end_ns" => kms_end },
            ],
        }
    }

    #[test]
    fn unobserved_misses_split_into_kms_and_presentation_slips() {
        let mut frames = vec![missed(6000, 4000), missed(4500, 4000), missed(4500, 5500)];
        evidence(&[], &mut frames);
        assert_eq!(frames[0]["primary_cause"].s(), "kms-submit-late");
        assert_eq!(frames[0]["cause_span_ns"], Value::Int(1000));
        assert_eq!(frames[1]["primary_cause"].s(), "presentation-slip");
        assert_eq!(frames[1]["cause_span_ns"], Value::Int(4500));
        assert_eq!(frames[2]["primary_cause"].s(), "unobserved");
    }

    #[test]
    fn blocking_work_prefers_specific_work() {
        let span = |name: &str, ts: f64, dur: f64| {
            obj! { "name" => name, "ph" => "X", "ts" => ts, "dur" => dur, "args" => obj! {} }
        };

        let wait = span("syncobj-wait", 1.1, 0.8);
        let handler = span("event-handler", 1.0, 0.95);
        let mut frames = vec![missed(0, 0)];
        frames[0].set("primary_cause", "deadline-plan");
        evidence(&[wait.into(), handler.into()], &mut frames);
        assert_eq!(frames[0]["primary_cause"].s(), "fence-wait");
        assert_eq!(frames[0]["cause_span_ns"], Value::Int(800));
        assert_eq!(frames[0]["contributing_causes"], list!["deadline-plan"]);
    }
}
