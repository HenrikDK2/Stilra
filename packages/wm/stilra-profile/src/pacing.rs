//! Pacing evidence: demand split, lead choice, GPU slack and cursor-only versus full GPU rate
//! (pacing.py).

use crate::json::Value;
use crate::num::{self, cmp};
use crate::obj;
use crate::trace::stamp;

/// Gaps above this end a pointer-motion interval.
const MOTION_GAP_NS: i64 = 100_000_000;

fn percentile(ordered: &[Value], share: f64) -> Value {
    let index = ((share * ordered.len() as f64) as usize).min(ordered.len() - 1);
    ordered[index].clone()
}

fn quantiles(values: impl IntoIterator<Item = Value>) -> Value {
    let mut values: Vec<Value> = values
        .into_iter()
        .filter(|value| !value.is_null())
        .collect();

    if values.is_empty() {
        return Value::Null;
    }

    values.sort_by(cmp);

    obj! {
        "p50" => percentile(&values, 0.5),
        "p99" => percentile(&values, 0.99),
        "n" => values.len(),
    }
}

/// Merge `pointer-motion` instants (every pointer source) into `[begin, end]` intervals.
fn motion_intervals(events: &[crate::events::Event]) -> Vec<(i64, i64)> {
    let mut stamps: Vec<i64> = events
        .iter()
        .map(|event| &**event)
        .filter(|event| event["name"].s() == "pointer-motion")
        .map(stamp)
        .collect();
    stamps.sort_unstable();
    let mut intervals: Vec<(i64, i64)> = Vec::new();

    for stamp in stamps {
        match intervals.last_mut() {
            Some(last) if stamp - last.1 <= MOTION_GAP_NS => last.1 = stamp,
            _ => intervals.push((stamp, stamp)),
        }
    }

    intervals.retain(|(begin, end)| end > begin);

    intervals
}

fn rate(count: usize, nanoseconds: &Value) -> Value {
    if nanoseconds.truthy() {
        Value::Float(count as f64 * 1e9 / nanoseconds.f())
    } else {
        Value::Null
    }
}

fn total(frame: &Value) -> Value {
    num::add(
        &num::add(&frame["demand_wake_ns"], &frame["demand_compose_ns"]),
        &frame["demand_gpu_ns"],
    )
}

pub fn summarize(motion: &[crate::events::Event], frames: &[Value], capture: &Value) -> Value {
    let duration = &capture["duration_ns"];
    let rows: Vec<&Value> = frames
        .iter()
        .filter(|frame| !frame["presented_ns"].is_null())
        .collect();
    let demands: Vec<&Value> = frames
        .iter()
        .filter(|frame| !frame["demand_gpu_ns"].is_null())
        .collect();
    let margins = demands.iter().filter_map(|frame| {
        let (deadline, target) = (&frame["repaint_deadline_ns"], &frame["target_vblank_ns"]);
        (deadline.truthy() && target.truthy())
            .then(|| num::sub(target, &num::add(deadline, &total(frame))))
    });
    let margins: Vec<Value> = margins.collect();
    let led: Vec<&Value> = demands
        .iter()
        .copied()
        .filter(|frame| frame["repaint_lead_ns"].truthy())
        .collect();
    let short = led
        .iter()
        .filter(|frame| cmp(&total(frame), &frame["repaint_lead_ns"]).is_gt())
        .count();
    let intervals = motion_intervals(motion);
    let motion_ns = Value::Int(intervals.iter().map(|(begin, end)| end - begin).sum());
    let during_motion = |frame: &Value| {
        let stamp = frame["presented_ns"].f();
        let index = intervals.partition_point(|(begin, _)| *begin as f64 <= stamp);
        index > 0 && stamp <= intervals[index - 1].1 as f64
    };

    let cursor = |frame: &&&Value| frame["cursor_only"].truthy();
    let full = rows.iter().filter(|frame| !cursor(frame)).count();
    let cursor_only = rows.iter().filter(cursor).count();
    let moving: Vec<&Value> = rows
        .iter()
        .copied()
        .filter(|frame| during_motion(frame))
        .collect();
    let moving_cursor = moving.iter().filter(cursor).count();
    let field = |rows: &[&Value], name: &str| {
        rows.iter()
            .map(|frame| frame[name].clone())
            .collect::<Vec<_>>()
    };

    obj! {
        "demand" => obj! {
            "wake_ns" => quantiles(field(&demands, "demand_wake_ns")),
            "compose_ns" => quantiles(field(&demands, "demand_compose_ns")),
            "gpu_ns" => quantiles(field(&demands, "demand_gpu_ns")),
            "vblank_margin_ns" => quantiles(margins),
        },
        "lead" => obj! {
            "chosen_ns" => quantiles(field(&led, "repaint_lead_ns")),
            "demand_ns" => quantiles(led.iter().map(|frame| total(frame))),
            "headroom_ns" => quantiles(
                led.iter().map(|frame| num::sub(&frame["repaint_lead_ns"], &total(frame))),
            ),
            "short_frames" => short,
            "frames" => led.len(),
        },
        "gpu_slack_ns" => quantiles(field(&rows, "gpu_slack_ns")),
        "commit_to_flip_ns" => quantiles(field(&rows, "commit_to_flip_ns")),
        "gpu_fps" => obj! {
            "full" => rate(full, duration),
            "cursor_only" => rate(cursor_only, duration),
            "full_frames" => full,
            "cursor_only_frames" => cursor_only,
            "pointer_motion_s" => motion_ns.f() / 1e9,
            "during_pointer_motion" => rate(moving.len(), &motion_ns),
            "during_motion_full" => rate(moving.len() - moving_cursor, &motion_ns),
            "during_motion_cursor_only" => rate(moving_cursor, &motion_ns),
        },
    }
}

fn span(row: &Value) -> String {
    if row.is_null() {
        return "n/a".into();
    }

    format!(
        "p50 {:.2} ms · p99 {:.2} ms",
        row["p50"].f() / 1e6,
        row["p99"].f() / 1e6
    )
}

fn fps_text(value: &Value) -> String {
    if value.is_null() {
        "n/a".into()
    } else {
        format!("{:.1}", value.f())
    }
}

pub fn markdown(pacing: &Value) -> Vec<String> {
    let (demand, lead, fps) = (&pacing["demand"], &pacing["lead"], &pacing["gpu_fps"]);
    let mut lines = vec![String::new(), "## Pacing".to_owned()];
    lines.push(format!(
        "- Demand · wake {} · compose {} · gpu {} · vblank margin {}",
        span(&demand["wake_ns"]),
        span(&demand["compose_ns"]),
        span(&demand["gpu_ns"]),
        span(&demand["vblank_margin_ns"])
    ));

    if lead["frames"].truthy() {
        lines.push(format!(
            "- Lead chosen {} · demand {} · headroom {} · demand over lead in {}/{} frames",
            span(&lead["chosen_ns"]),
            span(&lead["demand_ns"]),
            span(&lead["headroom_ns"]),
            crate::py::str_of(&lead["short_frames"]),
            crate::py::str_of(&lead["frames"])
        ));
    } else {
        lines.push(
            "- Lead versus demand unavailable: no frame-demand with a lead in this trace.".into(),
        );
    }

    lines.push(format!(
        "- GPU slack (fence signal to flip) {} · commit return to page flip {}",
        span(&pacing["gpu_slack_ns"]),
        span(&pacing["commit_to_flip_ns"])
    ));
    lines.push(format!(
        "- GPU frames/s · full {} ({}) · cursor-only {} ({}) · during pointer motion {} \
         (full {}, cursor-only {}) over {:.2} s of motion",
        fps_text(&fps["full"]),
        crate::py::str_of(&fps["full_frames"]),
        fps_text(&fps["cursor_only"]),
        crate::py::str_of(&fps["cursor_only_frames"]),
        fps_text(&fps["during_pointer_motion"]),
        fps_text(&fps["during_motion_full"]),
        fps_text(&fps["during_motion_cursor_only"]),
        fps["pointer_motion_s"].f()
    ));

    lines
}
