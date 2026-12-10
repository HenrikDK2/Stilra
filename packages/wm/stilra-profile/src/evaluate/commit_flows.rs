//! Commit summary and commit flow arrows on synthetic events (`check_commit_report` of
//! `scripts/profile/evaluate.py`).

use super::verdict;
use crate::commit_report::summarize;
use crate::events::{Applied, Events};
use crate::flows::commit_flows;
use crate::json::Value;
use crate::py::repr;
use crate::{list, obj};
use std::rc::Rc;

/// A desync dmabuf client committing every 3 ms: 1 commit per wake, 2/3 of wakes commit-free.
fn commit_report_errors() -> Vec<String> {
    let mut events = Events::default();

    for index in 0..300 {
        let token = if index % 3 == 0 { 2 } else { 7 };
        events.push(
            "event-handler",
            Rc::new(obj! {
                "ts" => f64::from(index) * 1000.0,
                "dur" => 300.0,
                "args" => obj! { "arg0" => token },
            }),
        );
    }

    for index in 0..100 {
        let args = obj! { "arg0" => 7, "arg1" => 42, "arg2" => 2 | 4 | 8, "arg3" => index };
        let ts = f64::from(index) * 3000.0 + 10.0;
        events.push(
            "surface-commit",
            Rc::new(obj! { "ts" => ts, "args" => args }),
        );
    }

    let mut applied = Applied::default();

    for commit in 0..40 {
        applied.add(7, commit);
    }

    let surfaces = list![obj! { "surface_id" => 7, "app_id" => "firefox" }];
    // Python passes `presented=None`; the Rust port counts presented frames as 0.
    let summary = summarize(&events, &surfaces, 0.3, &applied, 0);
    let row = &summary["surfaces"][0];
    let expected = summary.truthy()
        && summary["commits_per_s"].f().round_ties_even() == 333.0
        && summary["wakes_per_s"].f().round_ties_even() == 1000.0
        && summary["wakes_without_commit"].as_i64() == Some(200)
        && row["commits_per_wake"].as_f64() == Some(1.0)
        && row["coalesced"].as_i64() == Some(60)
        && row["kinds"] == obj! { "dmabuf" => 100 }
        && row["flags"]["fenced"].as_i64() == Some(100)
        && row["flags"]["subsurface"].as_i64() == Some(100)
        && row["flags"]["sync"].as_i64() == Some(0);

    if expected {
        Vec::new()
    } else {
        vec![format!(
            "commit report: unexpected summary {}",
            repr(&summary)
        )]
    }
}

fn event(name: &str, ns: i64, args: [i64; 3]) -> Value {
    obj! {
        "name" => name,
        "ts" => ns as f64 / 1000.0,
        "pid" => 1,
        "tid" => 2,
        "args" => obj! { "arg0" => args[0], "arg1" => args[1], "arg2" => args[2] },
    }
}

fn flow_errors() -> Vec<String> {
    let mut events = Events::default();
    events.push(
        "client-commit",
        Rc::new(event("client-commit", 1000, [7, 0, 0])),
    );
    events.push(
        "client-commit",
        Rc::new(event("client-commit", 2000, [7, 0, 0])),
    );
    events.push(
        "flow",
        Rc::new(event("surface-applied", 1500, [7, 0, 1000])),
    );
    events.push(
        "flow",
        Rc::new(event("surface-superseded", 2100, [7, 1000, 2000])),
    );
    events.push("flow", Rc::new(event("output-frame", 1600, [0, 0, 0])));

    let phases: Vec<(String, String)> = commit_flows(&events)
        .iter()
        .map(|row| (row["name"].s().to_owned(), row["ph"].s().to_owned()))
        .collect();
    let expected = [
        ("superseded", "s"),
        ("superseded", "f"),
        ("commit", "s"),
        ("commit", "t"),
        ("commit", "f"),
    ];
    let matches = phases.len() == expected.len()
        && phases
            .iter()
            .zip(expected)
            .all(|(found, wanted)| found.0 == wanted.0 && found.1 == wanted.1);

    if matches {
        return Vec::new();
    }

    let shown: Vec<String> = phases
        .iter()
        .map(|(name, phase)| format!("('{name}', '{phase}')"))
        .collect();

    vec![format!(
        "commit flows: unexpected phases [{}]",
        shown.join(", ")
    )]
}

#[test]
fn commit_report_and_flows() {
    let mut errors = commit_report_errors();
    errors.extend(flow_errors());

    verdict("commit report", &errors);
}
