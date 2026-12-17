//! Whole-capture rules: idle, redundant frames, memory and profiler overhead.

mod process;

#[cfg(test)]
mod tests;

use crate::diag_stats::{Context, Ordered, argi};
use crate::episodes::Episode;
use crate::json::{Dict, Value};
use crate::num;
use crate::obj;
use crate::py::{repr, round, round_value, str_of};
use crate::rule_text::{
    DUPLICATE_MIN_MIB, Finding, IDLE_HANDLERS_PER_S, IDLE_PROCESS_WAKEUPS_PER_S,
    NO_CHANGE_FRAME_SHARE, NO_CHANGE_MIN_FRAMES,
};

use crate::spanmap;

pub const MIB: f64 = (1u64 << 20) as f64;

/// `(context, data, episodes, episode dicts)`; the dicts are the episodes as findings embed them.
pub type GlobalRule = fn(&Context, &Value, &[Episode], &[Value]) -> Vec<Dict>;

pub const GLOBAL_RULES: &[GlobalRule] = &[
    idle_wakeups,
    no_change_frames,
    duplicate_copy,
    process::memory_growth,
    process::process_cpu,
    process::profiler_overhead,
];

fn idle_episode(context: &Context, episode: &Episode, value: &Value) -> Option<Dict> {
    let stats = &episode.stats;

    if episode.label != "idle" || stats.seconds < 2.0 {
        return None;
    }

    let mut tokens: Ordered<i128, i64> = Ordered::default();

    for index in context.window_spans(episode.begin, episode.end) {
        let span = context.spans[index];

        if span["name"].s() == "event-handler" && context.is_main(span) {
            *tokens.entry(argi(span, 0), || 0) += 1;
        }
    }

    let sum: i64 = tokens.values().sum();
    let rate = sum as f64 / stats.seconds;

    if rate < IDLE_HANDLERS_PER_S {
        return None;
    }

    let (token, count) = tokens.iter().fold(
        None,
        |best: Option<(i128, i64)>, (&token, &count)| match best {
            Some(current) if count <= current.1 => Some(current),
            _ => Some((token, count)),
        },
    )?;
    let source = spanmap::token_name(token);
    let symptom = format!(
        "idle {:.1} s: wm main loop woke {rate:.1}/s, {:.0}% from {source} (token {token})",
        stats.seconds,
        (100 * count) as f64 / sum as f64,
    );
    let entries = match spanmap::TOKENS
        .iter()
        .find(|row| i128::from(row.0) == token)
    {
        Some(row) => vec![row.2.strip_prefix(spanmap::WM).unwrap_or(row.2).to_owned()],
        None => spanmap::entries(&["event-handler"]),
    };
    let numbers = obj! {
        "wakeups_per_s" => round(rate, 1),
        "top_token" => token,
        "source" => source.as_str(),
    };

    Some(
        Finding::new(
            "idle-wakeups",
            1,
            stats.busy_ns as f64 / 1e6,
            symptom,
            numbers,
        )
        .culprit(obj! { "process" => "wm", "source" => source.as_str() })
        .entries(entries)
        .episode(Some(value))
        .make(),
    )
}

fn idle_wakeups(
    context: &Context,
    data: &Value,
    episodes: &[Episode],
    values: &[Value],
) -> Vec<Dict> {
    let mut found: Vec<Dict> = episodes
        .iter()
        .zip(values)
        .filter_map(|(episode, value)| idle_episode(context, episode, value))
        .collect();

    for row in data["idle"]["sources"].items() {
        let rate = &row["wakeups_per_s"];

        if rate.f() >= IDLE_PROCESS_WAKEUPS_PER_S {
            let symptom = format!(
                "idle gap: {} ({}) wakes {:.0}/s",
                str_of(&row["name"]),
                str_of(&row["pid"]),
                rate.f()
            );
            found.push(
                Finding::new(
                    "idle-wakeups",
                    1,
                    0,
                    symptom,
                    obj! { "wakeups_per_s" => round_value(rate, 1) },
                )
                .culprit(obj! { "process" => &row["name"], "pid" => &row["pid"] })
                .make(),
            );
        }
    }

    found
}

/// `(output, count)` counters in first-seen order.
fn bump(rows: &mut Vec<(Value, i64)>, key: &Value, by: i64) {
    match rows.iter_mut().find(|row| row.0 == *key) {
        Some(row) => row.1 += by,
        None => rows.push((key.clone(), by)),
    }
}

fn no_change_frames(
    context: &Context,
    _data: &Value,
    _episodes: &[Episode],
    _values: &[Value],
) -> Vec<Dict> {
    let mut frames: Vec<&Value> = context.frames.iter().collect();
    let order = |frame: &Value| {
        if frame["frame_ns"].truthy() {
            frame["frame_ns"].clone()
        } else {
            Value::Int(0)
        }
    };

    // perf-ok: stable order matters (ties keep input order)
    frames.sort_by(|a, b| num::cmp(&order(a), &order(b)));
    let mut last: Vec<(Value, Vec<(Value, Value)>)> = Vec::new();
    let mut same: Vec<(Value, i64)> = Vec::new();
    let mut total: Vec<(Value, i64)> = Vec::new();

    for frame in frames {
        let mut key: Vec<(Value, Value)> = frame["surfaces"]
            .items()
            .iter()
            .map(|row| (row["surface_id"].clone(), row["commit_sequence"].clone()))
            .collect();
        // perf-ok: stable order matters (ties keep input order)
        key.sort_by(|a, b| num::cmp(&a.0, &b.0).then_with(|| num::cmp(&a.1, &b.1)));
        let output = &frame["output"];
        bump(&mut total, output, 1);
        let previous = last.iter_mut().find(|row| row.0 == *output);
        let unchanged = previous.as_ref().is_some_and(|row| row.1 == key) && !key.is_empty();
        bump(&mut same, output, i64::from(unchanged));

        match previous {
            Some(row) => row.1 = key,
            None => last.push((output.clone(), key)),
        }
    }

    let mut found = Vec::new();

    for (output, count) in total {
        let unchanged = same
            .iter()
            .find(|row| row.0 == output)
            .map_or(0, |row| row.1);
        let share = unchanged as f64 / count as f64;

        if count as f64 >= NO_CHANGE_MIN_FRAMES && share >= NO_CHANGE_FRAME_SHARE {
            let symptom = format!(
                "{}: {unchanged}/{count} frame records listed the same surface commits as the \
                 prior record",
                str_of(&output)
            );
            let numbers =
                obj! { "frames" => count, "unchanged" => unchanged, "share" => round(share, 2) };
            found.push(
                Finding::new("no-change-frames", 1, 0, symptom, numbers)
                    .culprit(obj! { "output" => output })
                    .entries(spanmap::entries(&["repaint-scheduled", "compose"]))
                    .make(),
            );
        }
    }

    found
}

// Per-surface CPU pixel gauges (`profile/memory.rs`); peaks can occur at different times.
const CPU_COPIES: &[&str] = &[
    "Surface pixel copy",
    "Surface DMA-BUF fallback image",
    "Surface parked unscaled pixels",
    "Surface CPU reader copy",
    "Surface HDR native image",
];

/// Independent peaks for one process generation and surface.
#[derive(Default)]
struct Owner {
    sources: Vec<(&'static str, Value)>,
    peaks: Vec<Value>,
}

fn peak_text(row: &Value) -> String {
    let size = match (row["width"].as_i128(), row["height"].as_i128()) {
        (Some(w), Some(h)) if w > 0 && h > 0 => format!("{w}×{h}"),
        _ => "size unknown".into(),
    };
    format!(
        "{} {size} ({:.1} MiB)",
        row["source"].s().trim_start_matches("Surface "),
        row["bytes"].f() / MIB
    )
}

fn duplicate_copy(
    _context: &Context,
    data: &Value,
    _episodes: &[Episode],
    _values: &[Value],
) -> Vec<Dict> {
    let mut rows: Ordered<String, Owner> = Ordered::default();

    for row in data["memory"]["owners"].items() {
        let source = row["source"].s();

        let side = if source == "Surface Vulkan texture" {
            "gpu"
        } else {
            "cpu"
        };

        if CPU_COPIES.contains(&source) || side == "gpu" {
            let key = format!(
                "{}\0{}\0{}",
                repr(&row["pid"]),
                repr(&row["process_start_ticks"]),
                repr(&row["detail"])
            );
            let entry = rows.entry(key, Owner::default);
            entry.peaks.push(obj! {
                "pid" => &row["pid"], "detail" => &row["detail"], "source" => source,
                "width" => &row["peak_width"], "height" => &row["peak_height"],
                "bytes" => &row["peak"], "sample_ns" => &row["peak_sample_ns"],
            });

            match entry.sources.iter_mut().find(|item| item.0 == side) {
                Some(item) => item.1 = num::add(&item.1, &row["peak"]),
                None => entry
                    .sources
                    .push((side, num::add(&Value::Int(0), &row["peak"]))),
            }
        }
    }

    let mut found = Vec::new();

    for Owner { sources, peaks } in rows.values() {
        let pid = &peaks[0]["pid"];
        let detail = &peaks[0]["detail"];
        let get = |side: &str| {
            sources
                .iter()
                .find(|item| item.0 == side)
                .map(|item| item.1.clone())
                .unwrap_or_default()
        };

        let smallest = sources
            .iter()
            .map(|item| item.1.f())
            .fold(f64::INFINITY, f64::min);

        if sources.len() == 2 && smallest >= DUPLICATE_MIN_MIB * MIB {
            let (cpu, gpu) = (get("cpu"), get("gpu"));
            let descriptions = peaks.iter().map(peak_text).collect::<Vec<_>>().join(", ");
            let symptom = format!("{} independent peaks · {descriptions}", str_of(detail));
            found.push(
                Finding::new(
                    "duplicate-copy",
                    1,
                    0,
                    symptom,
                    obj! { "cpu_copy_bytes" => cpu, "gpu_texture_bytes" => gpu, "peaks" => peaks.clone() },
                )
                .culprit(obj! { "surface" => detail, "pid" => pid })
                .entries(spanmap::entries(&["surface-full-upload"]))
                .make(),
            );
        }
    }

    found
}
