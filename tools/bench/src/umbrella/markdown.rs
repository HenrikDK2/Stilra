//! Markdown sections of the desktop benchmark report (port of bench_markdown.py).

use super::latency::LatencyRun;
use crate::common::Result;
use crate::common::json::Json;

const PERCENTILES: [&str; 5] = ["min", "p50", "p95", "p99", "max"];
const NOISE_RANKS: [&str; 3] = ["p50", "p95", "p99"];
const RESOURCE_COUNTERS: [&str; 6] = [
    "voluntary",
    "involuntary",
    "rss_kib",
    "pss_kib",
    "read_bytes",
    "write_bytes",
];
pub const TIMING_WARNING: &str = concat!(
    "**SOFTWARE TIMING PROXIES exclude keyboard hardware, the kernel input path, ",
    "scanout and panel response.**"
);
const LATENCY_DESCRIPTION: &str = concat!(
    "Nearest-rank percentiles. All times in µs. Four warm-up iterations. ",
    "Keyboard enter/leave events pace injections. Load adds two CPU spin workers and one ",
    "scrolling photo-like XRGB8888 shm surface damaged in full on each frame callback. ",
    "No disk writer. Launch uses foot printing a seeded corpus. ",
    "Intervals end before cleanup shortcuts."
);
const RESOURCE_DESCRIPTION: &str = concat!(
    "RSS/PSS are endpoint snapshots. CPU is summed user and system ticks converted to ms. ",
    "Context switches approximate wakeups. I/O counts kernel-attributed storage bytes, ",
    "with N/A for inaccessible counters. Bench clients include the measurement driver. ",
    "Foot includes its child."
);

/// A value as Python's `str()` printed it (integral numbers without a fraction).
pub fn show(value: &Json) -> String {
    match value {
        Json::Null => "None".into(),
        Json::Bool(flag) => if *flag { "True" } else { "False" }.into(),
        Json::Num(number) if number.fract() == 0.0 && number.abs() < 1e16 => {
            format!("{}", *number as i64)
        }
        Json::Num(number) => number.to_string(),
        Json::Str(text) => text.clone(),
        other => other.write(),
    }
}

/// Member `key` as a number; an absent or non-numeric member is an error.
pub fn number(value: &Json, key: &str) -> Result<f64> {
    value
        .get(key)
        .as_f64()
        .ok_or_else(|| format!("report: missing number {key:?}"))
}

fn member<'a>(value: &'a Json, key: &str) -> Result<&'a Json> {
    match value.get(key) {
        Json::Null => Err(format!("report: missing {key:?}")),
        found => Ok(found),
    }
}

/// Render a Markdown table.
pub fn grid(columns: &[&str], rows: &[Vec<String>]) -> String {
    let mut lines = vec![columns.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>()];
    lines.push(vec!["---".to_owned(); columns.len()]);
    lines.extend(rows.iter().cloned());

    lines
        .iter()
        .map(|row| format!("| {} |", row.join(" | ")))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn latency_section(runs: &[LatencyRun]) -> Result<Vec<String>> {
    let mut rows = Vec::new();

    for run in runs {
        for (metric, stats) in run.result.get("metrics_ns").fields() {
            let mut row = vec![run.name.clone(), metric.clone(), show(member(stats, "n")?)];

            for column in PERCENTILES {
                row.push(format!("{:.3}", number(stats, column)? / 1000.0));
            }

            rows.push(row);
        }
    }

    let columns = ["Run", "Metric", "n", "min", "p50", "p95", "p99", "max"];

    Ok(vec![
        "## Latency".into(),
        LATENCY_DESCRIPTION.into(),
        grid(&columns, &rows),
        concat!(
            "All requested iterations joined. ",
            "Zero timeouts, missing events or malformed trace lines."
        )
        .into(),
    ])
}

/// Spread of send-to-frame percentiles across the first three idle focus runs.
pub fn noise_section(runs: &[LatencyRun]) -> Result<Vec<String>> {
    let mut rows = Vec::new();

    for rank in NOISE_RANKS {
        let mut values = Vec::new();

        for run in runs.iter().take(3) {
            let frame = member(run.result.get("metrics_ns"), "send_frame")?;
            values.push(number(frame, rank)? / 1000.0);
        }

        let high = values.iter().copied().fold(f64::MIN, f64::max);
        let low = values.iter().copied().fold(f64::MAX, f64::min);
        let mut row = vec![rank.to_owned()];
        row.extend(values.iter().map(|value| format!("{value:.3}")));
        row.push(format!("{:.3}", high - low));
        row.push(format!("{:.1}%", 100.0 * (high / low - 1.0)));
        rows.push(row);
    }

    let columns = [
        "Rank",
        "Run 1 µs",
        "Run 2 µs",
        "Run 3 µs",
        "Range µs",
        "Range %",
    ];

    Ok(vec![
        "## Back-to-back idle focus noise".into(),
        "Spread across three runs for send to frame, relative to the smallest run estimate.".into(),
        grid(&columns, &rows),
    ])
}

pub fn motion_cpu_lines(runs: &[LatencyRun]) -> Vec<String> {
    runs.iter()
        .filter_map(|run| {
            let nanos = run.result.get("wm_cpu_ns_per_motion").as_f64()?;

            Some(format!(
                "{} compositor CPU per motion: {:.3} µs.",
                run.name,
                nanos / 1000.0
            ))
        })
        .collect()
}

fn resource_rows(resources: &Json) -> Result<Vec<Vec<String>>> {
    let clock = number(resources, "clock_ticks_per_second")?;
    let mut rows = Vec::new();

    for phase in ["idle", "active"] {
        let window = member(resources, phase)?;
        let elapsed = number(window, "elapsed_ns")? / 1e9;

        for (group, counters) in member(window, "groups")?.fields() {
            let cpu_ms = 1000.0 * number(counters, "cpu_ticks")? / clock;
            let mut row = vec![
                format!("{phase} {elapsed:.2}s"),
                group.clone(),
                format!("{cpu_ms:.1}"),
            ];

            for key in RESOURCE_COUNTERS {
                row.push(match counters.get(key) {
                    Json::Null => "N/A".to_owned(),
                    value => show(value),
                });
            }

            rows.push(row);
        }
    }

    Ok(rows)
}

pub fn resources_section(resources: &Json) -> Result<Vec<String>> {
    let columns = [
        "Window",
        "Process",
        "CPU ms",
        "Voluntary",
        "Involuntary",
        "RSS KiB",
        "PSS KiB",
        "Read B",
        "Write B",
    ];
    let startup = number(member(resources, "startup_ns")?, "p50")? / 1e6;
    let first_start = number(resources, "first_start_ns")? / 1e6;
    let artifacts: Vec<Vec<String>> = member(resources, "artifact_bytes")?
        .fields()
        .iter()
        .map(|(name, bytes)| vec![name.clone(), show(bytes)])
        .collect();

    Ok(vec![
        "## Resources".into(),
        format!(
            "Startup (20 fresh processes, warm filesystem cache allowed): \
             first {first_start:.3} ms, median {startup:.3} ms. \
             Parent connects upon receiving the compositor readiness line."
        ),
        RESOURCE_DESCRIPTION.into(),
        grid(&columns, &resource_rows(resources)?),
        grid(&["Release artifact", "Bytes"], &artifacts),
    ])
}

pub fn effects_section(effect_rows: &[&Json]) -> Result<Vec<String>> {
    let mut rows = Vec::new();

    for row in effect_rows {
        let mut cells = vec![
            show(member(row, "operation")?),
            show(member(row, "size")?),
            show(member(row, "run")?),
            show(member(row, "n")?),
        ];

        for key in ["p50", "p95", "p99", "cold_max"] {
            cells.push(format!("{:.3}", number(row, key)? / 1e6));
        }

        rows.push(cells);
    }

    let columns = [
        "Operation",
        "Output",
        "Run",
        "Frames",
        "p50",
        "p95",
        "p99",
        "Cold max",
    ];

    Ok(vec![
        "## Fixed effects (75% opacity, blur 24, 20% frost)".into(),
        concat!(
            "Compositor frame costs in ms. Cold max is the largest of the first five ",
            "qualifying frames."
        )
        .into(),
        grid(&columns, &rows),
    ])
}
