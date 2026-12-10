//! Per-output deadline and stage findings and the frame-time helpers they rank by (analysis.py).

use super::{distribution, frame_time, json_key};
use crate::json::{Dict, Value};
use crate::num::{self, cmp};
use crate::{obj, py};
use std::cmp::Ordering;

pub(super) fn miss_stage(reason: &Value) -> Option<&'static str> {
    match reason.as_str()? {
        "compose_over_budget" => Some("compose"),
        "repaint_timer_late" => Some("timer_late"),
        "fence" => Some("fence"),
        "scanout" => Some("flip"),
        _ => None,
    }
}

pub(super) fn missed_time(frame: &Value) -> Value {
    if let Some(stage) = miss_stage(&frame["miss_reason"]) {
        let time = &frame["stages_ns"][stage];

        if time.truthy() {
            return time.clone();
        }
    }

    frame_time(frame)
}

/// `frame_time(frame) or None`.
pub(super) fn timed(frame: &Value) -> Value {
    let time = frame_time(frame);

    if time.truthy() { time } else { Value::Null }
}

pub(super) fn deadline_findings(
    output: &Value,
    rows: &[&Value],
    findings: &mut Vec<Value>,
) -> Dict {
    let mut misses: Vec<(&Value, i64)> = Vec::new();

    for row in rows {
        let reason = &row["miss_reason"];

        if reason.truthy() {
            match misses.iter_mut().find(|(seen, _)| *seen == reason) {
                Some((_, count)) => *count += 1,
                None => misses.push((reason, 1)),
            }
        }
    }

    for (reason, count) in &misses {
        let mut worst: Option<(&Value, Value)> = None;

        for row in rows.iter().filter(|row| &row["miss_reason"] == *reason) {
            let time = missed_time(row);

            if worst
                .as_ref()
                .is_none_or(|(_, best)| cmp(&time, best) == Ordering::Greater)
            {
                worst = Some((row, time));
            }
        }

        let Some((worst, measured)) = worst else {
            continue;
        };

        let refresh = &worst["refresh_ns"];

        let severity = if refresh.truthy() {
            num::div(&measured, refresh)
        } else {
            Value::Int(1)
        };

        let score = if cmp(&Value::Int(1), &severity) == Ordering::Greater {
            Value::Int(1)
        } else {
            severity
        };
        let stage = miss_stage(reason).unwrap_or("frame");
        findings.push(obj! {
            "kind" => "deadline",
            "score" => score,
            "count" => *count,
            "output" => output,
            "cause" => *reason,
            "evidence" => format!(
                "{}: {count}/{} frames missed with {}; worst was frame {} at {:.2} ms {stage}",
                py::str_of(output),
                rows.len(),
                py::str_of(reason),
                py::str_of(&worst["frame"]),
                measured.f() / 1e6
            ),
        });
    }

    misses
        .into_iter()
        .map(|(reason, count)| (json_key(reason), Value::Int(count)))
        .collect()
}

pub(super) fn stage_findings(
    output: &Value,
    rows: &[&Value],
    compose: &Value,
    findings: &mut Vec<Value>,
) {
    if !(compose.truthy() && compose["p99"].truthy()) {
        return;
    }

    let threshold = &compose["p99"];

    for stage in ["blur", "shadow", "scale", "icc", "upload"] {
        let shares: Vec<Value> = rows
            .iter()
            .filter(|row| {
                let compose = &row["stages_ns"]["compose"];

                let compose = if compose.truthy() {
                    compose.clone()
                } else {
                    Value::Int(0)
                };
                num::ge(&compose, threshold) && !row["stages_ns"][stage].is_null()
            })
            .map(|row| {
                num::div(
                    &num::mul(&Value::Int(100), &row["stages_ns"][stage]),
                    &row["stages_ns"]["compose"],
                )
            })
            .collect();

        if shares.is_empty() {
            continue;
        }

        let count = shares.len();
        let share = distribution(shares)["p50"].clone();

        if num::ge(&share, &Value::Int(20)) {
            findings.push(obj! {
                "kind" => "stage",
                "score" => num::div(&share, &Value::Int(101)),
                "output" => output,
                "cause" => stage,
                "evidence" => format!(
                    "{stage} is {:.0}% of compose time on {} (median share across {count} \
                     frames at or above compose p99)",
                    share.f(),
                    py::str_of(output)
                ),
            });
        }
    }
}
