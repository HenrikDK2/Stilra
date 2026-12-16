//! Idle budget: motion. What one pointer-motion event costs the compositor, per
//! time window.
//!
//! Inputs are the wm trace instants `pointer-motion`, `motion-cpu` (arg0 thread CPU ns),
//! `compose-damage` (rects, damaged px, output px; 0 rects = redraw without damage), `cursor-path`
//! (0 plane, 1 gpu pass, 2 cpu blend) and `cursor-refused` (index into [`REFUSALS`], mirroring
//! `packages/stilra-wm/main/src/profile/motion.rs`).

mod delivery;

use crate::events::Events;
use crate::json::{Dict, Value};
use crate::{num, obj, py};
use std::collections::BTreeMap;

const NAMES: [&str; 5] = [
    "pointer-motion",
    "motion-cpu",
    "compose-damage",
    "cursor-path",
    "cursor-refused",
];
const PATHS: [&str; 3] = ["plane", "gpu-pass", "cpu-blend"];
const REFUSALS: [&str; 18] = [
    "no-plane",
    "not-moved",
    "scene-dirty",
    "not-gpu-frame",
    "scanned-out",
    "modeset",
    "variable-refresh",
    "not-vsync",
    "may-tear",
    "plane-hidden",
    "sprite-too-big",
    "software-cursor-forced",
    "capture-blocks",
    "output-color",
    "sdr-output",
    "presented-direct",
    "dma-release-pending",
    "gpu-images-dirty",
];
const WINDOW_S: f64 = 1.0;

/// Python `arg(event, index)`: an integer argument, 0 otherwise.
fn arg(event: &Value, index: usize) -> i64 {
    match &event["args"][format!("arg{index}").as_str()] {
        Value::Int(number) => *number,
        Value::Bool(flag) => i64::from(*flag),
        _ => 0,
    }
}

/// Python `Counter[name] += count` keeping first-seen order.
fn count(counter: &mut Dict, name: &str, amount: &Value) {
    let total = num::add(counter.get(name).unwrap_or(&Value::Int(0)), amount);
    counter.insert(name, total);
}

fn mean_us(cpu: &[i64]) -> Value {
    if cpu.is_empty() {
        return Value::Null;
    }

    let total: i128 = cpu.iter().map(|value| i128::from(*value)).sum();

    Value::Float(total as f64 / cpu.len() as f64 / 1000.0)
}

/// One window: rates and per-event ratios; ratios are `None` without motion.
fn window_row(index: i64, events: &[Vec<&Value>; 5]) -> Value {
    let motion = events[0].len();
    let cpu: Vec<i64> = events[1].iter().map(|event| arg(event, 0)).collect();
    let damage = &events[2];
    let empty = damage.iter().filter(|event| arg(event, 0) == 0).count();
    let full = damage
        .iter()
        .filter(|event| arg(event, 2) != 0 && arg(event, 1) >= arg(event, 2))
        .count();
    let mut paths = Dict::new();

    for event in &events[3] {
        let path = arg(event, 0);

        // Python indexes negative values from the end.
        if (-3..3).contains(&path) {
            count(
                &mut paths,
                PATHS[path.rem_euclid(3) as usize],
                &Value::Int(1),
            );
        }
    }

    let mut reasons = Dict::new();

    for event in &events[4] {
        let reason = arg(event, 0);

        if (1..=REFUSALS.len() as i64).contains(&reason) {
            count(
                &mut reasons,
                REFUSALS[(reason - 1) as usize],
                &Value::Int(1),
            );
        }
    }

    let composes = damage.len();

    obj! {
        "window" => index,
        "motion_per_s" => motion as f64 / WINDOW_S,
        "frames" => composes as i64,
        "frames_per_motion" => if motion > 0 {
            Value::Float(composes as f64 / motion as f64)
        } else {
            Value::Null
        },
        "cpu_us_per_motion" => mean_us(&cpu),
        "redraws_without_damage" => empty as i64,
        "full_composes" => full as i64,
        "damaged_composes" => composes as i64 - empty as i64 - full as i64,
        "cursor_paths" => paths,
        "refusals" => reasons,
    }
}

/// Python float `a // b`.
fn floor_div(left: f64, right: f64) -> f64 {
    let modulo = left % right;
    let mut quotient = (left - modulo) / right;

    if modulo != 0.0 && ((right < 0.0) != (modulo < 0.0)) {
        quotient -= 1.0;
    }

    if quotient == 0.0 {
        return 0.0;
    }

    let floor = quotient.floor();

    if quotient - floor > 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

fn sum_counters(rows: &[Value], key: &str) -> Dict {
    let mut total = Dict::new();

    for row in rows {
        for (name, amount) in row[key].entries() {
            count(&mut total, name, amount);
        }
    }

    total
}

/// Per-window rows over every window that saw motion, plus whole-capture totals.
pub fn summarize(events: &Events) -> Value {
    let stamps: Vec<Vec<&Value>> = NAMES
        .iter()
        .map(|name| {
            let mut rows: Vec<&Value> = events.get(name).iter().map(|event| &**event).collect();
            // perf-ok: stable order matters (ties keep input order)
            rows.sort_by(|left, right| num::cmp(&left["ts"], &right["ts"]));
            rows
        })
        .collect();

    if stamps[0].is_empty() {
        return Value::Null;
    }

    let origin = num::min(stamps.iter().flatten().map(|event| &event["ts"]))
        .cloned()
        .unwrap_or_default();
    let width = WINDOW_S * 1e6;
    let mut windows: BTreeMap<i64, [Vec<&Value>; 5]> = BTreeMap::new();

    for (position, rows) in stamps.iter().enumerate() {
        for event in rows {
            let index = floor_div(num::sub(&event["ts"], &origin).f(), width) as i64;
            windows.entry(index).or_default()[position].push(event);
        }
    }

    let rows: Vec<Value> = windows
        .iter()
        .map(|(index, slot)| window_row(*index, slot))
        .filter(|row| row["motion_per_s"].truthy() || row["frames"].truthy())
        .collect();
    let total = |key: &str| crate::resources::py_sum(rows.iter().map(|row| &row[key]));
    let cpu: Vec<i64> = stamps[1].iter().map(|event| arg(event, 0)).collect();
    let totals = obj! {
        "motion_events" => stamps[0].len() as i64,
        "frames" => total("frames"),
        "redraws_without_damage" => total("redraws_without_damage"),
        "full_composes" => total("full_composes"),
        "damaged_composes" => total("damaged_composes"),
        "cursor_paths" => sum_counters(&rows, "cursor_paths"),
        "refusals" => sum_counters(&rows, "refusals"),
        "cpu_us_per_motion" => mean_us(&cpu),
    };

    obj! { "dispatch_delivery" => delivery::summary(events), "window_s" => WINDOW_S, "windows" => rows, "totals" => totals }
}

fn number(value: &Value, unit: &str) -> String {
    if value.is_null() {
        "n/a".into()
    } else {
        format!("{:.1}{unit}", value.f())
    }
}

fn sorted_pairs(counter: &Value, pair: &str, separator: &str) -> String {
    let mut items: Vec<(&crate::json::Key, &Value)> = counter.entries().collect();
    // perf-ok: stable order matters (ties keep input order)
    items.sort_by(|left, right| left.0.cmp(right.0));

    items
        .iter()
        .map(|(key, value)| format!("{key}{pair}{}", py::str_of(value)))
        .collect::<Vec<_>>()
        .join(separator)
}

fn or(text: String, fallback: &str) -> String {
    if text.is_empty() {
        fallback.into()
    } else {
        text
    }
}

/// report.md "Idle budget: motion".
pub fn markdown(summary: &Value) -> Vec<String> {
    if !summary.truthy() {
        return Vec::new();
    }

    let totals = &summary["totals"];
    let mut lines = vec![
        String::new(),
        "## Idle budget: motion".into(),
        delivery::line(&summary["dispatch_delivery"]),
        format!(
            "- {} motion events, {} composes ({} full, {} damaged-rect, {} without damage), \
             {} wm thread CPU per event",
            py::str_of(&totals["motion_events"]),
            py::str_of(&totals["frames"]),
            py::str_of(&totals["full_composes"]),
            py::str_of(&totals["damaged_composes"]),
            py::str_of(&totals["redraws_without_damage"]),
            number(&totals["cpu_us_per_motion"], " µs")
        ),
        format!(
            "- cursor path: {}",
            or(sorted_pairs(&totals["cursor_paths"], " ", ", "), "none")
        ),
        format!(
            "- cursor-only refused: {}",
            or(sorted_pairs(&totals["refusals"], " ", ", "), "never")
        ),
        String::new(),
        "| window | ev/s | frames/ev | µs CPU/ev | no damage | full | damaged | path | refused |"
            .into(),
        "|---|---|---|---|---|---|---|---|---|".into(),
    ];

    for row in summary["windows"].items() {
        lines.push(format!(
            "| {} | {:.0} | {} | {} | {} | {} | {} | {} | {} |",
            py::str_of(&row["window"]),
            row["motion_per_s"].f(),
            number(&row["frames_per_motion"], ""),
            number(&row["cpu_us_per_motion"], ""),
            py::str_of(&row["redraws_without_damage"]),
            py::str_of(&row["full_composes"]),
            py::str_of(&row["damaged_composes"]),
            or(sorted_pairs(&row["cursor_paths"], ":", " "), "-"),
            or(sorted_pairs(&row["refusals"], ":", " "), "-"),
        ));
    }

    lines
}
