//! Owner-approved performance gauges beside the resource report: idle cost, every Stilra
//! process, memory over time, disk I/O and impact on clients. They derive from `samples.jsonl`
//! rows, frames and the idle budget; missing readings stay null. Separate from the W5 gauges
//! (VRAM, library memory, scanout routes, CPU sampler, client peak).

mod client;
mod markdown;
mod process;
mod series;
#[cfg(test)]
mod tests;

pub use markdown::markdown;

use crate::json::Value;
use crate::obj;
use crate::py::round;
use series::{Key, Point, group, seconds};
use std::collections::BTreeMap;

/// The longest idle period `(start_ns, end_ns)` of `periods`.
fn longest(periods: &Value) -> Option<(i64, i64)> {
    periods
        .items()
        .iter()
        .map(|period| (period["start_ns"].i(), period["end_ns"].i()))
        .max_by_key(|(start, end)| end - start)
}

/// Process rows, highest score first, with the combined score of the session.
fn processes(series: &BTreeMap<Key, Vec<Point>>, ticks: f64) -> Value {
    let mut rows: Vec<Value> = series
        .iter()
        .filter_map(|(key, points)| process::gauge(*key, points, ticks))
        .collect();
    // perf-ok: stable order matters (ties keep input order)
    rows.sort_by(|left, right| right["score"].f().total_cmp(&left["score"].f()));
    let total: f64 = rows.iter().map(|row| row["score"].f()).sum();
    let wm = rows.iter().find(|row| stilra_score::is_wm(row["name"].s()));

    obj! {
        "score_total" => round(total, 3),
        "wm_wakeups_per_s" => wm.map_or(Value::Null, |row| row["wakeups_per_s"].clone()),
        "processes" => rows,
    }
}

/// Poll sources and timer programming per component, from the idle budget.
fn sources(budget: &Value) -> Vec<Value> {
    budget["wakeups"]
        .items()
        .iter()
        .map(|wake| {
            let arms: i64 = wake["timer_sites"].items().iter().map(|site| site["arms"].i()).sum();
            let polls: Vec<Value> = wake["sources"]
                .items()
                .iter()
                .map(|source| obj! { "name" => &source["name"], "per_s" => &source["per_s"] })
                .collect();
            obj! { "component" => &wake["component"], "pid" => &wake["pid"], "sources" => polls, "timer_arms" => arms }
        })
        .collect()
}

/// Cache directory growth over the capture, from the `cache_bytes` the sampler records.
fn cache(samples: &[Value]) -> Value {
    let read = |sample: &Value| {
        Some((
            sample["mono_ns"].as_i64()?,
            sample["system"]["cache_bytes"].as_i64()?,
        ))
    };
    let (Some(first), Some(last)) = (
        samples.iter().find_map(read),
        samples.iter().rev().find_map(read),
    ) else {
        return obj! { "available" => false };
    };
    let window = (last.0 - first.0) as f64 / 1e9;

    obj! {
        "available" => true, "bytes" => last.1, "growth_bytes" => last.1 - first.1,
        "growth_bytes_per_hour" => if window > 0.0 {
            Value::Float(round((last.1 - first.1) as f64 * 3600.0 / window, 1))
        } else { Value::Null },
    }
}

/// `report.json` `gauges`.
pub fn summarize(
    samples: &[Value],
    ticks: &Value,
    frames: &[Value],
    idle: &Value,
    budget: &Value,
) -> Value {
    let ticks = ticks.f();
    let whole = group(samples, None);
    let window = longest(&idle["periods"]);
    let idle_data = match window {
        Some((start, end)) => {
            let quiet = group(samples, Some((start, end)));
            let mut data = processes(&quiet, ticks);
            data.set("available", true);
            data.set("window_s", round((end - start) as f64 / 1e9, 3));
            data.set("sources", sources(budget));
            data
        }
        None => {
            obj! { "available" => false, "reason" => "no idle period of two seconds without a frame" }
        }
    };
    let whole_s = whole
        .values()
        .filter_map(|points| seconds(points))
        .fold(0.0, f64::max);
    let mut all = processes(&whole, ticks);
    all.set("window_s", round(whole_s, 3));

    obj! { "all" => all, "idle" => idle_data, "cache" => cache(samples), "client" => client::summarize(frames) }
}
