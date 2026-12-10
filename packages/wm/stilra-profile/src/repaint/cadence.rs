//! Presentation cadence and main-loop wait split (repaint.py `cadence`, `markdown`).

use super::{end, larger, smaller};
use crate::analysis::{Key, key};
use crate::json::Value;
use crate::num::{self, cmp};
use crate::trace::stamp;
use crate::{obj, py};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub fn cadence(
    events: &[crate::events::Event],
    frames: &[Value],
    capture: &Value,
    session: &Value,
    samples: &[Value],
    overwritten: i64,
) -> Value {
    let duration = &capture["duration_ns"];
    let mut start = capture["start_mono_ns"].clone();

    if start.is_null() && !samples.is_empty() {
        start = samples[0]["mono_ns"].clone();
    }

    let stop = if start.is_null() {
        Value::Null
    } else {
        num::add(&start, duration)
    };
    let first = events
        .iter()
        .find(|event| matches!(event["name"].s(), "event-handler" | "repaint-wait"))
        .map_or(Value::Null, |event| Value::Int(stamp(event)));
    let window = if overwritten != 0 && first.truthy() && stop.truthy() {
        larger(
            Value::Int(0),
            num::sub(&stop, &larger(first.clone(), start.clone())),
        )
    } else {
        Value::Null
    };
    let mut waits: HashMap<Key, Value> = HashMap::new();

    for event in events
        .iter()
        .filter(|event| event["name"].s() == "repaint-wait")
    {
        let at = Value::Int(stamp(event));

        let begin = if start.is_null() {
            at
        } else {
            larger(start.clone(), at)
        };
        let until = Value::Int(end(event));

        let finish = if stop.is_null() {
            until
        } else {
            smaller(stop.clone(), until)
        };
        let slot = waits
            .entry(key(&event["args"]["arg0"]))
            .or_insert(Value::Int(0));
        *slot = num::add(slot, &larger(Value::Int(0), num::sub(&finish, &begin)));
    }

    let mut rates = Vec::new();

    for output in session["outputs"].items() {
        let name = &output["name"];
        let mut seen = HashSet::new();
        let presented: Vec<&Value> = frames
            .iter()
            .filter(|frame| &frame["output"] == name)
            .map(|frame| &frame["presented_ns"])
            .filter(|time| {
                !time.is_null()
                    && (start.is_null()
                        || (num::ge(time, &start) && cmp(time, &stop) != Ordering::Greater))
            })
            .filter(|time| seen.insert(key(time)))
            .collect();
        let count = presented.len();

        let retained = if window.truthy() {
            let kept = presented
                .iter()
                .filter(|time| num::ge(time, &first))
                .count();
            Value::Float(kept as f64 * 1e9 / window.f())
        } else {
            Value::Null
        };
        rates.push(obj! {
            "output" => name,
            "presented" => count,
            "hz" => if duration.truthy() {
                Value::Float(count as f64 * 1e9 / duration.f())
            } else {
                Value::Int(0)
            },
            "refresh_hz" => num::div(&output["refresh_mhz"], &Value::Int(1000)),
            "retained_hz" => retained,
        });
    }

    let wait = |state: i128| {
        waits
            .get(&Key::Int(state))
            .cloned()
            .unwrap_or(Value::Int(0))
    };

    let waited = (1..=3).any(|state| wait(state).truthy());

    obj! {
        "rates" => rates,
        "retained_tail_ns" => window,
        "wait_ns" => if waited {
            obj! { "no_repaint" => wait(1), "flip_pending" => wait(2), "paced" => wait(3) }
        } else {
            Value::Null
        },
    }
}

pub fn markdown(cadence: &Value, surface_paths: &Value) -> Vec<String> {
    let mut lines = vec![String::new(), "## Presentation cadence".to_owned()];

    for row in cadence["rates"].items() {
        let mut text = format!(
            "- {} · {} observed presents · {:.2} frames/s over capture · {:.2} Hz refresh",
            py::str_of(&row["output"]),
            py::str_of(&row["presented"]),
            row["hz"].f(),
            row["refresh_hz"].f()
        );

        if !row["retained_hz"].is_null() {
            text.push_str(&format!(
                " · {:.2} frames/s in retained tail",
                row["retained_hz"].f()
            ));
        }

        lines.push(text);
    }

    if !cadence["retained_tail_ns"].is_null() {
        lines.push(format!(
            "- Retained main-loop tail after overwrite · {:.2} s",
            cadence["retained_tail_ns"].f() / 1e9
        ));
    }

    let waits = &cadence["wait_ns"];

    if waits.truthy() {
        lines.push(format!(
            "- No repaint request {:.3} s · blocked on pending flip/vblank {:.3} s · \
             waiting for repaint timer {:.3} s",
            waits["no_repaint"].f() / 1e9,
            waits["flip_pending"].f() / 1e9,
            waits["paced"].f() / 1e9
        ));
    } else {
        lines.push("- No-repaint and blocked time unavailable in this trace.".into());
    }

    for row in surface_paths.items() {
        let modifier = match row["modifier"].as_i128() {
            Some(modifier) if !row["modifier"].is_null() => format!("{modifier:#018x}"),
            _ => "unknown".into(),
        };

        let format = if row["format"].truthy() {
            py::str_of(&row["format"])
        } else {
            "unknown".into()
        };
        lines.push(format!(
            "- {:.2} ms {} for surface {} · format {format} · modifier {modifier} · {}",
            row["duration_ns"].f() / 1e6,
            py::str_of(&row["path"]),
            py::str_of(&row["surface"]),
            py::str_of(&row["reason"])
        ));
    }

    lines
}
