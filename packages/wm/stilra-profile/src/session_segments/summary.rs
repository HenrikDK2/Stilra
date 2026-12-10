//! What the report says about the whole-session span (`Recording.summary`).

use super::Recording;
use crate::json::{Dict, Value};
use crate::num;
use crate::py::str_of;

/// Followed by how many segments the event sections keep.
const EVERY_SEGMENT_COUNTED: &str = " · every segment is counted below, but trace.json and the \
                                     event sections (cadence, commits, input) keep the newest ";

/// Python `f"{value:.Nf}"` of an int or float value.
fn fixed(value: &Value, digits: usize) -> String {
    format!("{:.digits$}", value.f())
}

fn or_none(value: Option<i64>) -> Value {
    value.map_or(Value::Null, Value::from)
}

/// The eight event names with the most busy time over the whole session.
fn busiest(recording: &Recording, span: &Value) -> Vec<Value> {
    let mut busiest: Vec<&(String, [i128; 2])> = recording.totals.iter().collect();
    busiest.sort_by(|left, right| right.1[1].cmp(&left.1[1]).then(right.1[0].cmp(&left.1[0])));

    busiest
        .into_iter()
        .take(8)
        .map(|(name, [count, busy])| {
            let count = Value::from(*count);
            let busy_value = Value::from(*busy);
            crate::obj! {
                "name" => name.as_str(),
                "count" => count.clone(),
                "per_s" => num::div(&count, span),
                "busy_ms" => num::div(&busy_value, &Value::Float(1e6)),
                "busy_percent" => num::div(
                    &num::div(&num::mul(&Value::Int(100), &busy_value), &Value::Float(1e9)),
                    span,
                ),
            }
        })
        .collect()
}

/// `end_ns` is when the dump was taken.
pub fn summary(recording: &Recording, frames_from_ns: Option<i64>, end_ns: i64) -> Value {
    let mib = f64::from(1 << 20);
    let empty = crate::obj! {};

    let pruned = if recording.pruned.truthy() {
        &recording.pruned
    } else {
        &empty
    };
    let first = recording.first_ns();
    let last = Some(recording.last_ns().unwrap_or(0).max(end_ns)).filter(|last| *last != 0);

    let span_s = match (first, last) {
        (Some(first), Some(last)) if last >= first => Value::Float((last - first) as f64 / 1e9),
        _ => Value::Int(0),
    };

    let field = |key: &str| {
        pruned
            .as_dict()
            .and_then(|dict| dict.get(key))
            .cloned()
            .unwrap_or(Value::Int(0))
    };

    let (segments, read, covered, skipped) = (
        recording.rows.len(),
        recording.read,
        recording.covered,
        recording.skipped,
    );
    let mut result = Dict::new();
    result.insert("segments", segments);
    result.insert("segments_read", read);
    result.insert("segments_in_trace", covered);
    result.insert("segments_unreadable", skipped);
    result.insert("first_ns", or_none(first));
    result.insert("last_ns", or_none(last));
    result.insert("span_s", span_s.clone());
    result.insert("pruned_segments", field("pruned_segments"));
    result.insert("pruned_bytes", field("pruned_bytes"));
    result.insert("pruned_before_ns", field("pruned_before_ns"));
    result.insert("frames_from_ns", or_none(frames_from_ns));
    let mut line = format!(
        "Session span {} s (monotonic {} to {} ns) · {read} of {segments} segments read{}",
        fixed(&span_s, 1),
        str_of(&or_none(first)),
        str_of(&or_none(last)),
        if covered != 0 {
            format!(", {covered} already in the compositor trace")
        } else {
            String::new()
        },
    );

    if skipped != 0 {
        line += &format!(" ({skipped} unreadable)");
    }

    if field("pruned_segments").truthy() {
        line += &format!(
            " · PRUNED {} oldest segments ({:.1} MiB): nothing before monotonic {} ns is recorded",
            str_of(&field("pruned_segments")),
            field("pruned_bytes").f() / mib,
            str_of(&field("pruned_before_ns")),
        );
    } else {
        line += " · nothing pruned";
    }

    if read > recording.analysed {
        line += EVERY_SEGMENT_COUNTED;
        line += &(recording.analysed + covered).to_string();
    }

    if let (Some(frames), Some(first), Some(last)) =
        (frames_from_ns.filter(|frames| *frames != 0), first, last)
        && frames > first
    {
        line += &format!(
            " · frame sections cover only the newest {:.1} s",
            (last - frames) as f64 / 1e9
        );
    }

    let span = if span_s.truthy() {
        span_s
    } else {
        Value::Int(1)
    };
    let events = busiest(recording, &span);
    let lines: Vec<Value> = events
        .iter()
        .map(|row| {
            Value::from(format!(
                "  - {}: {} events ({}/s), {} ms busy ({}% of the span)",
                row["name"].s(),
                str_of(&row["count"]),
                fixed(&row["per_s"], 1),
                fixed(&row["busy_ms"], 1),
                fixed(&row["busy_percent"], 2),
            ))
        })
        .collect();
    result.insert("events", events);
    result.insert("line", line);
    result.insert("lines", lines);

    Value::Dict(result)
}
