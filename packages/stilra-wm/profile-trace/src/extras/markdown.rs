//! report.md sections for the recorder sidecars.

use crate::json::Value;
use crate::py::str_of;

/// Bound in µs of the log2 bucket holding `fraction` of handlers (`None` if unknown).
fn handler_percentile(histogram: &Value, fraction: f64) -> Option<String> {
    let total: f64 = histogram.items().iter().map(Value::f).sum();

    if total == 0.0 {
        return None;
    }

    let mut seen = 0.0;

    for (bucket, count) in histogram.items().iter().enumerate() {
        seen += count.f();

        if seen >= fraction * total {
            return Some(if bucket + 1 == histogram.items().len() && bucket > 0 {
                format!("≥{}", 1u128.checked_shl((bucket - 1).try_into().ok()?)?)
            } else {
                format!("<{}", 1u128.checked_shl(bucket.try_into().ok()?)?)
            });
        }
    }

    None
}

/// Handler time of one wake source: cumulative and p50/p99 from the in-process histogram.
fn handler_text(row: &Value) -> String {
    let histogram = &row["handler_log2_us"];
    let Some(p50) = handler_percentile(histogram, 0.5) else {
        return String::new();
    };

    let p99 = handler_percentile(histogram, 0.99).unwrap_or_else(|| "None".to_owned());
    let busy = row["busy_ns"].f() / 1e6;

    format!(" · handler {busy:.1} ms total, p50 {p50} µs, p99 {p99} µs")
}

fn overhead_line(row: &Value) -> String {
    let sampler = &row["sampler"];
    let elapsed = sampler["elapsed_ns"].f();
    let cpu = sampler["cpu_ns"].f();

    let percent = if elapsed != 0.0 {
        format!("{:.3}%", 100.0 * cpu / elapsed)
    } else {
        "n/a".into()
    };
    let heavy_ticks = sampler["heavy_ticks"].f();
    let ticks = sampler["ticks"].f();
    let heavy = (heavy_ticks != 0.0).then(|| sampler["heavy_cpu_ns"].f() / heavy_ticks / 1e3);
    let light =
        (ticks > heavy_ticks).then(|| sampler["light_cpu_ns"].f() / (ticks - heavy_ticks) / 1e3);
    let ticks_text: Vec<String> = [("heavy", heavy), ("light", light)]
        .iter()
        .filter_map(|(name, value)| value.map(|value| format!("{name} {value:.0} µs/tick")))
        .collect();
    let ticks_text = ticks_text.join(", ");

    let suffix = if ticks_text.is_empty() {
        String::new()
    } else {
        format!(" ({ticks_text})")
    };

    format!(
        "- {} ({}) · rings {} B reserved / {} B resident / {} B occupied · sampler {} Hz \
         {percent} of one core{suffix}",
        str_of(&row["component"]),
        str_of(&row["pid"]),
        str_of(&row["ring_bytes_reserved"]),
        str_of(&row["ring_bytes_resident"]),
        str_of(&row["ring_bytes_occupied"]),
        str_of(&sampler["hz"]),
    )
}

/// ` (N% of reserved)`: how much of the ring budget this capture used; empty if unknown.
fn ring_fill(rings: &Value) -> String {
    let (used, reserved) = (&rings["occupied_bytes"], &rings["reserved_bytes"]);

    if used.is_null() || !reserved.truthy() {
        return String::new();
    }

    format!(" ({:.0}% of reserved)", 100.0 * used.f() / reserved.f())
}

fn or_dash(value: &Value) -> String {
    if value.truthy() {
        str_of(value)
    } else {
        "—".into()
    }
}

fn wakeup_lines(data: &Value, lines: &mut Vec<String>) {
    lines.extend(["".into(), "## Wakeup sources".into()]);
    let rows = &data["wakeups"].items()[..data["wakeups"].len().min(12)];

    for row in rows {
        lines.push(format!(
            "- {} ({}) · {} · {:.1}/s · {} total{}",
            str_of(&row["component"]),
            str_of(&row["pid"]),
            str_of(&row["source"]),
            row["per_s"].f(),
            str_of(&row["total"]),
            handler_text(row)
        ));
    }

    if rows.is_empty() {
        lines.push("Wakeup counters unavailable for this capture.".into());
    }

    let surfaces = &data["surfaces"];
    lines.extend(["".into(), "## Surface identities".into()]);

    if surfaces.is_null() {
        lines.push("Surface identity unavailable for this capture.".into());
    }

    for row in surfaces.items().iter().take(24) {
        lines.push(format!(
            "- #{} · {} · {} · {} pid {}",
            str_of(&row["id"]),
            or_dash(&row["app_id"]),
            str_of(&row["role"]),
            or_dash(&row["exe"]),
            or_dash(&row["pid"])
        ));
    }
}

fn snapshot_lines(snapshot: &Value, lines: &mut Vec<String>) {
    lines.extend(["".into(), "## Memory snapshot".into()]);

    if snapshot.is_null() {
        lines.push("Memory snapshot unavailable for this capture.".into());
        return;
    }

    let heap = &snapshot["heap"];
    lines.push(format!(
        "- wm heap · RSS {} KiB · anon PSS {} KiB",
        str_of(&heap["rss_kib"]),
        str_of(&heap["pss_anon_kib"])
    ));
    let duplicated = snapshot["surfaces"]
        .items()
        .iter()
        .filter(|row| row["duplicated"].truthy());

    for row in duplicated.take(12) {
        let holders: Vec<String> = row["holders"].items().iter().map(str_of).collect();
        lines.push(format!(
            "- Surface #{} held {}× ({}): {} B counted in several categories",
            str_of(&row["id"]),
            holders.len(),
            holders.join(", "),
            str_of(&row["bytes"])
        ));
    }
}

fn profiler_lines(profiler: &Value, lines: &mut Vec<String>) {
    let sampler = &profiler["resource_sampler"];
    let rings = &profiler["trace_rings"];
    lines.extend([
        String::new(),
        "## Profiler overhead".into(),
        format!(
            "- Resource sampler · {} Hz · {}% of one core · {} B resident",
            str_of(&sampler["hz"]),
            str_of(&sampler["cpu_percent"]),
            str_of(&sampler["ring_bytes_resident"])
        ),
        format!(
            "- Trace rings · {} B reserved · {} B resident · {} B used{} · {} overwritten",
            str_of(&rings["reserved_bytes"]),
            str_of(&rings["resident_bytes"]),
            str_of(&rings["occupied_bytes"]),
            ring_fill(rings),
            str_of(&rings["overwritten"])
        ),
    ]);
    let block = &profiler["loop_block_ns"];

    if !block.is_null() {
        lines.push(format!(
            "- Dump blocked the compositor loop {:.3} ms",
            block.f() / 1e6
        ));
    }
}

/// report.md: wakeup sources, surface identities, memory snapshot and profiler overhead.
pub fn markdown(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    wakeup_lines(data, &mut lines);
    snapshot_lines(&data["memory_snapshot"], &mut lines);
    let profiler = &data["profiler"];

    if profiler.truthy() {
        profiler_lines(profiler, &mut lines);
    }

    let rows = &data["process_overhead"];

    if rows.truthy() {
        if !profiler.truthy() {
            lines.extend(["".into(), "## Profiler overhead".into()]);
        }

        lines.push("Per process:".into());
        lines.extend(rows.items().iter().map(overhead_line));
    }

    lines
}

#[test]
fn handler_bounds() {
    let mut counts = vec![Value::Int(0); 16];
    counts[0] = 1.into();
    counts[15] = 1.into();
    let text = handler_text(&crate::obj! {"handler_log2_us"=>counts});
    assert!(
        text.contains("p50 <1 µs") && text.contains("p99 ≥16384 µs"),
        "{text}"
    );
}
