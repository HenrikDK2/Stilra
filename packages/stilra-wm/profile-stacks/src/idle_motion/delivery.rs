//! Match the compositor's pointer send marker to its exact dispatch timestamp.
//! Multiple pointer targets can emit multiple sends for one dispatch.
use crate::analysis::distribution;
use crate::events::Events;
use crate::json::Value;
use crate::{events, obj};
use std::collections::HashMap;

fn key(event: &Value, dispatch: i64) -> Option<(i64, i64, i64)> {
    let (Value::Int(pid), Value::Int(tid)) = (&event["pid"], &event["tid"]) else {
        return None;
    };
    (dispatch > 0 && event["ts"].is_number()).then_some((*pid, *tid, dispatch))
}

pub(super) fn summary(events: &Events) -> Value {
    let mut starts = HashMap::new();
    let mut eligible = 0;
    for event in events.get("pointer-dispatch") {
        if event["args"]["arg1"] != Value::Int(1) {
            continue;
        }
        eligible += 1;
        if let Some(key) = key(event, events::stamp(event)) {
            starts
                .entry(key)
                .and_modify(|unique| *unique = false)
                .or_insert(true);
        }
    }
    let deliveries = events.get("pointer-delivery");
    let mut matched = HashMap::new();
    for event in deliveries {
        let Value::Int(start) = event["args"]["arg3"] else {
            continue;
        };
        let Some(key) = key(event, start) else {
            continue;
        };

        let end = events::stamp(event);
        if starts.get(&key) == Some(&true) && end >= start {
            let first = matched.entry(key).or_insert(end);
            *first = (*first).min(end);
        }
    }
    let times = distribution(
        matched
            .iter()
            .map(|((_, _, start), end)| Value::Int(end - start)),
    );
    obj! {
        "eligible_dispatches" => eligible, "delivery_markers" => deliveries.len(),
        "matched_dispatches" => matched.len(), "first_send_ns" => times,
    }
}

pub(super) fn line(row: &Value) -> String {
    let times = &row["first_send_ns"];
    let result = if times.is_null() {
        "unavailable".into()
    } else {
        format!(
            "p50 {:.2} µs, p95 {:.2} µs",
            times["p50"].f() / 1000.,
            times["p95"].f() / 1000.
        )
    };
    format!(
        "- Pointer dispatch to first WM send · {}/{} matched · {result}. Client receipt and presentation remain unverified.",
        row["matched_dispatches"].i(),
        row["eligible_dispatches"].i()
    )
}

#[test]
fn first_send_requires_unique_dispatch_and_matching_thread_even_without_frames() {
    let mut events = Events::default();
    for start in [10, 20, 20, 30, 40] {
        events.push(
            "pointer-dispatch",
            obj! {"pid" => 1,"tid" => 1,"ts" => start,"args" => obj! {"arg1"=>1}}.into(),
        );
    }
    for (start, end, tid) in [
        (10, 14, 1),
        (10, 12, 1),
        (20, 21, 1),
        (30, 29, 1),
        (40, 41, 2),
    ] {
        events.push(
            "pointer-delivery",
            obj! {"pid" => 1,"tid" => tid,"ts" => end,"args" => obj! {"arg3"=>start*1000}}.into(),
        );
    }
    let row = summary(&events);
    assert_eq!(row["eligible_dispatches"].i(), 5);
    assert_eq!(row["matched_dispatches"].i(), 1);
    assert_eq!(row["first_send_ns"]["p95"].i(), 2000);
    assert!(summary(&Events::default())["first_send_ns"].is_null());
}
