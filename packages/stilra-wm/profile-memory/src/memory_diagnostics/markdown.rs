//! Compact tables share one renderer between the sidecar and the main report.

mod detail;

use super::checkpoint::uint;
use crate::json::Value;

pub(super) fn label(value: &Value) -> String {
    value
        .s()
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .replace('|', "\\|")
        .replace('`', "'")
}

pub(super) fn integer(value: &Value) -> String {
    uint(value).map_or_else(|| "unavailable".into(), |value| value.to_string())
}

pub(super) fn number(value: &Value, divisor: f64, signed: bool) -> String {
    if !matches!(value, Value::Int(_) | Value::Big(_)) {
        return "unavailable".into();
    }
    if signed {
        format!("{:+.2}", value.f() / divisor)
    } else {
        format!("{:.2}", value.f() / divisor)
    }
}

pub(super) fn retained(value: &Value, divisor: f64) -> String {
    format!(
        "{} → {} ({})",
        number(&value["begin"], divisor, false),
        number(&value["end"], divisor, false),
        number(&value["delta"], divisor, true)
    )
}

fn counter(value: &Value, divisor: f64) -> String {
    if value["status"].s() == "counter_reset" {
        "reset".into()
    } else if divisor == 1.0 {
        uint(&value["delta"]).map_or_else(|| "unavailable".into(), |value| value.to_string())
    } else {
        number(&value["delta"], divisor, false)
    }
}

fn memory_row(name: &str, values: &Value) -> String {
    let fields = [
        "pss_kib",
        "swap_pss_kib",
        "rss_kib",
        "private_kib",
        "shared_kib",
        "swap_kib",
    ];
    let cells: Vec<_> = fields
        .iter()
        .map(|field| retained(&values[*field], 1024.0))
        .collect();
    format!("| {name} | {} |", cells.join(" | "))
}

fn memory_header(lines: &mut Vec<String>) {
    lines.extend([
        "".into(),
        "Values are before → after (signed change), in MiB; unavailable remains unknown.".into(),
        "".into(),
        "| Interval | PSS | SwapPss | RSS | Private | Shared | Swap |".into(),
        "| --- | --- | --- | --- | --- | --- | --- |".into(),
    ]);
}

fn sampled(rows: &[Value], lines: &mut Vec<String>) {
    lines.extend([
        "".into(), "Observed in-phase periodic PSS peaks".into(), "".into(),
        "| Phase | Peak MiB | Samples | Peak read interval (ms from start) | Leading / trailing / max gap ms | Boundary reads excluded |".into(),
        "| --- | ---: | ---: | --- | --- | ---: |".into(),
    ]);
    for row in rows {
        let peak = &row["sampled_pss"];
        let offset = |key| {
            uint(&peak[key]).zip(uint(&row["start_ns"])).map_or_else(
                || "unavailable".into(),
                |(stamp, start)| format!("{:.2}", stamp.saturating_sub(start) as f64 / 1e6),
            )
        };
        let gaps: Vec<_> = ["leading_gap_ns", "trailing_gap_ns", "max_gap_ns"]
            .iter()
            .map(|field| number(&peak[*field], 1e6, false))
            .collect();
        lines.push(format!(
            "| {} | {} | {} | {}–{} | {} | {} |",
            label(&row["name"]),
            number(&peak["peak_kib"], 1024.0, false),
            integer(&peak["sample_count"]),
            offset("peak_start_ns"),
            offset("peak_end_ns"),
            gaps.join(" / "),
            integer(&peak["boundary_excluded"])
        ));
    }
    lines.push("Only complete periodic read windows inside the phase count. Missing windows, identity mismatches and missing PSS are counted in JSON. Gaps can hide higher peaks; a sampled peak is not the true peak.".into());
}

fn context(rows: &[Value], lines: &mut Vec<String>) {
    lines.extend([
        "".into(), "Fault and host context changes".into(), "".into(),
        "| Phase | Minor / major faults Δ | Host swap in / out Δ pages | Host memory PSI some / full Δ ms | Host I/O PSI some / full Δ ms | Host available MiB before → after (Δ) |".into(),
        "| --- | --- | --- | --- | --- | --- |".into(),
    ]);
    for row in rows {
        let points = &row["checkpoints"];
        let pair = |group: &str, first: &str, last: &str, divisor: f64| {
            format!(
                "{} / {}",
                counter(&points[group][first], divisor),
                counter(&points[group][last], divisor)
            )
        };
        lines.push(format!(
            "| {} | {} | {} | {} | {} | {} |",
            label(&row["name"]),
            pair("process", "minor_faults", "major_faults", 1.0),
            pair("host", "swap_in_pages", "swap_out_pages", 1.0),
            pair("host", "memory_some_us", "memory_full_us", 1000.0),
            pair("host", "io_some_us", "io_full_us", 1000.0),
            retained(&points["host"]["mem_available_kib"], 1024.0)
        ));
    }
    lines.push("Fault deltas require the same PID and process start ticks; decreasing cumulative counters are reset/unavailable. Swap and PSI are host-wide context and do not establish WM causation.".into());
}

fn phases(data: &Value, lines: &mut Vec<String>) {
    let rows = data["rows"].items();
    if rows.is_empty() {
        lines.push(format!(
            "- Workload phase evidence unavailable: {}.",
            label(&data["reason"])
        ));
        return;
    }

    memory_header(lines);
    for row in rows {
        lines.push(memory_row(
            &label(&row["name"]),
            &row["checkpoints"]["process"],
        ));
    }
    lines.push("Endpoint reads and owner requests surround the workload. Their changes cover the interval between checkpoint reads, including work outside the phase; they are not proof of a leak.".into());
    for row in rows.iter().filter(|row| row["status"].s() != "observed") {
        lines.push(format!(
            "- {} unavailable: {}.",
            label(&row["name"]),
            label(&row["reason"])
        ));
    }
    sampled(rows, lines);
    context(rows, lines);
    detail::owners(rows, lines);
}

/// A separate top-level section lets old captures show missing evidence explicitly.
pub fn markdown(data: &Value) -> Vec<String> {
    let mut lines = vec!["".into(), "## Memory diagnostics".into(), "".into()];
    phases(&data["phases"], &mut lines);
    let dump = &data["dump"];
    lines.extend([
        "".into(),
        "### WM dump retained difference".into(),
        "".into(),
    ]);
    if dump["checkpoints"].is_null() {
        lines.push(format!("Unavailable: {}.", label(&dump["reason"])));
    } else {
        memory_header(&mut lines);
        lines.push(memory_row(
            "Synchronous dump",
            &dump["checkpoints"]["process"],
        ));
        lines.push("These endpoints measure retained difference across the synchronous WM dump, not its transient peak or an exact attribution of profiler overhead.".into());
    }
    detail::snapshot(&data["snapshot"], &mut lines);
    lines
}
