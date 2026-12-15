//! Split a capture into seconds with and without user input (input_split.py).
//!
//! A capture taken while the owner moves the mouse mixes input cost with idle cost, so totals and
//! episode rows overstate idle. Input seconds are full seconds in which the wm loop woke for an
//! input device (evdev or fake input tokens, `spanmap::input_token`), read from the per-second
//! buckets of `wm.wakeups.json`. For the no-input seconds the report shows wm CPU (user and kernel
//! time from resource samples whose interval lies wholly in such seconds) and loop wakes/s by
//! source.

use crate::extras::{glob, read, token};
use crate::json::Value;
use crate::py::{round, str_of};
use crate::{num, obj, spanmap};
use std::collections::HashSet;
use std::path::Path;

const SECOND: i64 = 1_000_000_000;

fn wm_wakeups(directory: &Path) -> Option<Value> {
    glob(directory, ".wakeups.json")
        .iter()
        .map(|path| read(path))
        .find(|document| document.as_dict().is_some() && document["component"].s() == "wm")
}

/// User and kernel CPU % of `pid` over sample intervals inside `seconds`, or `None`.
fn cpu(samples: &[Value], pid: &Value, seconds: &HashSet<i64>, ticks: f64) -> Value {
    let (mut user, mut system, mut observed) = (0.0, 0.0, 0.0);
    let rows: Vec<(i64, &Value)> = samples
        .iter()
        .flat_map(|sample| {
            sample["processes"]
                .items()
                .iter()
                .filter(|process| process["pid"] == *pid)
                .map(|process| (sample["mono_ns"].i(), process))
        })
        .collect();

    for pair in rows.windows(2) {
        let ((begin, before), (end, after)) = (pair[0], pair[1]);

        if end <= begin || before["started"] != after["started"] {
            continue;
        }

        if !(begin.div_euclid(SECOND)..=(end - 1).div_euclid(SECOND))
            .all(|second| seconds.contains(&second))
        {
            continue;
        }

        user += num::sub(&after["utime"], &before["utime"]).f() / ticks;
        system += num::sub(&after["stime"], &before["stime"]).f() / ticks;
        observed += (end - begin) as f64 / SECOND as f64;
    }

    if observed == 0.0 {
        return Value::Null;
    }

    obj! {
        "seconds" => round(observed, 2),
        "cpu_percent" => 100.0 * (user + system) / observed,
        "user_percent" => 100.0 * user / observed,
        "system_percent" => 100.0 * system / observed,
    }
}

fn rates(document: &Value, seconds: &HashSet<i64>, usage: Value) -> Value {
    if seconds.is_empty() {
        return obj! { "wakes_per_s" => 0, "sources" => Value::List(Vec::new()), "cpu" => usage };
    }

    let mut rows = Vec::new();

    for source in document["sources"].items() {
        let pairs = source["per_second"].items();
        let count = crate::resources::py_sum(
            pairs
                .iter()
                .filter(|pair| seconds.contains(&pair[0].i().div_euclid(SECOND)))
                .map(|pair| &pair[1]),
        );

        if count.truthy() {
            let label = spanmap::source_label("wm", source["name"].s(), source["token"].as_i128());
            let per_s = num::div(&count, &Value::Int(seconds.len() as i64));
            rows.push(obj! { "source" => label, "per_s" => per_s });
        }
    }

    rows.sort_by(|left, right| {
        (-left["per_s"].f())
            .partial_cmp(&-right["per_s"].f())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let total = crate::resources::py_sum(rows.iter().map(|row| &row["per_s"]));
    rows.truncate(8);

    obj! { "wakes_per_s" => total, "sources" => rows, "cpu" => usage }
}

/// report.json `input_split`.
pub fn summarize(directory: &Path, samples: &[Value], capture: &Value) -> Value {
    let document = wm_wakeups(directory);

    let begin = if capture.has("start_mono_ns") {
        capture["start_mono_ns"].i()
    } else {
        0
    };
    let end = begin + capture["duration_ns"].i();
    let full: HashSet<i64> = ((-((-begin).div_euclid(SECOND)))..end.div_euclid(SECOND)).collect();

    let Some(document) = document.filter(|_| !full.is_empty()) else {
        return obj! { "status" => "unavailable", "reason" => "no wm wakeup counters" };
    };

    let inputs: HashSet<i64> = document["sources"]
        .items()
        .iter()
        .filter(|source| spanmap::input_token(token(&source["token"])))
        .flat_map(|source| source["per_second"].items().iter())
        .filter(|pair| pair[1].truthy())
        .map(|pair| pair[0].i().div_euclid(SECOND))
        .filter(|second| full.contains(second))
        .collect();
    let quiet: HashSet<i64> = full.difference(&inputs).copied().collect();

    let status = match (inputs.is_empty(), quiet.is_empty()) {
        (false, false) => "mixed",
        (false, true) => "input",
        _ => "no-input",
    };

    let ticks = if capture["clock_ticks"].truthy() {
        capture["clock_ticks"].f()
    } else {
        100.0
    };
    let pid = &capture["wm_pid"];

    obj! {
        "status" => status,
        "samples" => !samples.is_empty(),
        "seconds" => full.len() as i64,
        "input_s" => inputs.len() as i64,
        "no_input_s" => quiet.len() as i64,
        "no_input" => rates(&document, &quiet, cpu(samples, pid, &quiet, ticks)),
        "input" => rates(&document, &inputs, cpu(samples, pid, &inputs, ticks)),
    }
}

fn side_text(side: &Value, samples: bool) -> String {
    let usage = &side["cpu"];

    let cpu_text = if usage.truthy() {
        format!(
            "wm CPU {:.2}% (user {:.2}% · kernel {:.2}%, {:.1} s of samples)",
            usage["cpu_percent"].f(),
            usage["user_percent"].f(),
            usage["system_percent"].f(),
            usage["seconds"].f()
        )
    } else {
        let why = if samples {
            "no sample interval fits"
        } else {
            "no resource samples in this bundle"
        };
        format!("wm CPU unavailable ({why})")
    };
    let sources: Vec<String> = side["sources"]
        .items()
        .iter()
        .map(|row| format!("{} {:.1}/s", str_of(&row["source"]), row["per_s"].f()))
        .collect();
    let sources = sources.join(", ");

    let tail = if sources.is_empty() {
        String::new()
    } else {
        format!(": {sources}")
    };

    format!(
        "{cpu_text} · loop wakes {:.1}/s{tail}",
        side["wakes_per_s"].f()
    )
}

/// report.md "Input and no-input seconds".
pub fn markdown(split: &Value) -> Vec<String> {
    if !split.truthy() || split["status"].s() == "unavailable" {
        return Vec::new();
    }

    let mut lines = vec![String::new(), "## Input-device wake counters".to_owned()];
    lines.push("Only evdev and fake-input tokens count. Wayland input can still be active without these wakes.".into());
    let samples = split["samples"].truthy();
    let status = split["status"].s();

    if status != "mixed" {
        let (what, side) = if status == "input" {
            ("device wake in every", &split["input"])
        } else {
            ("no device wake in any", &split["no_input"])
        };
        lines.push(format!(
            "- {what} one of {} full seconds · {}",
            str_of(&split["seconds"]),
            side_text(side, samples)
        ));
        return lines;
    }

    lines.extend([
        format!(
            "- Input-device wakes in {} of {} full seconds.",
            str_of(&split["input_s"]),
            str_of(&split["seconds"])
        ),
        format!(
            "- Without device wakes ({} s): {}",
            str_of(&split["no_input_s"]),
            side_text(&split["no_input"], samples)
        ),
        format!(
            "- With device wakes ({} s): {}",
            str_of(&split["input_s"]),
            side_text(&split["input"], samples)
        ),
    ]);

    lines
}
