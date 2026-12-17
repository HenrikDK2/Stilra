//! report.md `## Idle budget` lines.

use crate::idle_dispatch;
use crate::json::Value;
use crate::py::str_of;

const MIB: f64 = 1_048_576.0;
/// Rows of each list shown here; report.json keeps every row.
const SHOWN: usize = 20;
const SOURCES_SHOWN: usize = 12;
const ARMED_SHOWN: usize = 4;

/// Pointer to the rows of `total` that a list left out.
fn more(lines: &mut Vec<String>, indent: &str, total: usize, shown: usize) {
    if total > shown {
        lines.push(format!("{indent}- {} more in report.json", total - shown));
    }
}

fn place(row: &Value) -> String {
    if row["file"].truthy() {
        format!("{}:{}", str_of(&row["file"]), str_of(&row["line"]))
    } else {
        "no line info".into()
    }
}

fn from(row: &Value) -> String {
    let called = &row["called_from"];

    if called.truthy() {
        format!(" · from {}", str_of(called))
    } else {
        String::new()
    }
}

/// Kernel vs user share of the samples, or why the kernel part is missing.
fn kernel_line(cpu: &Value) -> String {
    match cpu["kernel_included"].as_bool() {
        Some(true) => format!(
            "  - kernel {:.1}% / user {:.1}% of samples ({} in kernel mode)",
            cpu["kernel_percent"].f(),
            100.0 - cpu["kernel_percent"].f(),
            str_of(&cpu["kernel_samples"]),
        ),
        Some(false) => "  - kernel samples excluded (perf_event_paranoid > 1 without CAP_PERFMON, \
            or the timer sampler): user-mode only, syscall-heavy threads are understated"
            .into(),
        None => "  - kernel/user split unavailable (capture predates kernel sampling)".into(),
    }
}

fn cpu_lines(lines: &mut Vec<String>, cpu: &Value, duration: f64) {
    lines.push(format!(
        "- {} ({}) CPU sampler: {}",
        str_of(&cpu["component"]),
        str_of(&cpu["pid"]),
        str_of(&cpu["status"])
    ));

    if cpu["thread_cpu"].truthy() {
        let threads: Vec<String> = cpu["thread_cpu"]
            .items()
            .iter()
            .take(8)
            .map(|row| format!("{} {:.2} s", str_of(&row["thread"]), row["cpu_s"].f()))
            .collect();
        lines.push(format!(
            "  - thread CPU since start: {}",
            threads.join(", ")
        ));
    }

    if !cpu["samples"].truthy() {
        lines.push(format!(
            "  - 0 samples in {duration:.1} s: sampled CPU attribution unavailable."
        ));
        return;
    }

    lines.push(format!(
        "  - {} samples = {} s CPU ({}% of one core), lost {}, uncovered threads {}",
        str_of(&cpu["samples"]),
        str_of(&cpu["cpu_s"]),
        str_of(&cpu["cpu_percent"]),
        str_of(&cpu["lost"]),
        str_of(&cpu["uncovered_threads"]),
    ));

    lines.push(kernel_line(cpu));

    for row in cpu["top"].items().iter().take(SHOWN) {
        lines.push(format!(
            "  - {} s self · {} total · {} · {}{}",
            str_of(&row["self_cpu_s"]),
            str_of(&row["total_samples"]),
            str_of(&row["function"]),
            place(row),
            from(row),
        ));
    }
    more(lines, "  ", cpu["top"].items().len(), SHOWN);

    if !cpu["inclusive"].items().is_empty() {
        lines.push("  - Inclusive stack counts overlap. Each frame counts once per sample.".into());
        for row in cpu["inclusive"].items().iter().take(SHOWN) {
            lines.push(format!(
                "    - {}/{} stacks · {} self · {} · {}",
                str_of(&row["total_samples"]),
                str_of(&cpu["samples"]),
                str_of(&row["self_samples"]),
                str_of(&row["function"]),
                place(row)
            ));
        }
        more(lines, "    ", cpu["inclusive"].items().len(), SHOWN);
    }

    for source in cpu["by_source"].items().iter().take(SOURCES_SHOWN) {
        lines.push(format!(
            "  - source {}: {} s",
            str_of(&source["source"]),
            str_of(&source["cpu_s"])
        ));

        for row in source["top"].items().iter().take(5) {
            lines.push(format!(
                "    - {} s · {} · {}{}",
                str_of(&row["self_cpu_s"]),
                str_of(&row["function"]),
                place(row),
                from(row)
            ));
        }
        more(lines, "    ", source["top"].items().len(), 5);
    }
    more(lines, "  ", cpu["by_source"].items().len(), SOURCES_SHOWN);
}

fn wake_lines(lines: &mut Vec<String>, wake: &Value) {
    lines.push(format!(
        "- {} ({}) wakeups by source",
        str_of(&wake["component"]),
        str_of(&wake["pid"])
    ));

    for source in wake["sources"].items().iter().take(SHOWN) {
        let sites: Vec<String> = source["armed_at"]
            .items()
            .iter()
            .take(ARMED_SHOWN)
            .map(|site| {
                format!(
                    "{}:{} ×{} (min {} ms)",
                    str_of(&site["file"]),
                    str_of(&site["line"]),
                    str_of(&site["arms"]),
                    str_of(&site["min_delay_ms"])
                )
            })
            .collect();
        let sites = sites.join(", ");

        let armed = if sites.is_empty() {
            String::new()
        } else {
            format!(" · armed at {sites}")
        };
        let measured = source["dispatch"]["dispatches"].truthy() || source["busy_ms"].truthy();
        let elapsed = if measured {
            format!("{} ms", str_of(&source["busy_ms"]))
        } else {
            "unavailable".into()
        };
        lines.push(format!(
            "  - {} · {}/s · handlers {elapsed}{armed}",
            str_of(&source["name"]),
            str_of(&source["per_s"]),
        ));
        lines.extend(idle_dispatch::markdown(&source["dispatch"]));
    }
    more(lines, "  ", wake["sources"].items().len(), SHOWN);
}

/// Report lines of the idle budget; empty without one.
pub fn markdown(budget: &Value) -> Vec<String> {
    if !budget.truthy() {
        return Vec::new();
    }

    let mut lines = vec![String::new(), "## Idle budget".to_owned()];
    let duration = budget["duration_s"].f();

    if !budget["cpu"].items().is_empty() {
        lines.push("Check that mapped binaries match the recording. A reused path can resolve to unrelated functions.".into());
    }
    for cpu in budget["cpu"].items() {
        cpu_lines(&mut lines, cpu, duration);
    }

    for wake in budget["wakeups"].items() {
        wake_lines(&mut lines, wake);
    }

    for wake in budget["wakeups"].items() {
        for timer in wake["timer_sites"].items().iter().take(5) {
            let token = if timer["token"].truthy() {
                str_of(&timer["token"])
            } else {
                "unknown".into()
            };
            lines.push(format!(
                "- {} ({}) · {}:{} · {} timer programming attempts including disarms · token {token} · wake count separate",
                str_of(&wake["component"]), str_of(&wake["pid"]),
                str_of(&timer["file"]),str_of(&timer["line"]),str_of(&timer["arms"])
            ));
        }
    }

    for row in budget["profiler_cost"].items() {
        lines.push(format!(
            "- profiler cost {} ({}): resource sampler {}% + CPU drain {}% of one core; \
             trace rings {:.1} MiB resident of {:.1} MiB reserved",
            str_of(&row["component"]),
            str_of(&row["pid"]),
            str_of(&row["resource_sampler_cpu_percent"]),
            str_of(&row["cpu_drain_cpu_percent"]),
            row["ring_bytes_resident"].f() / MIB,
            row["ring_bytes_reserved"].f() / MIB,
        ));
    }

    lines.extend(session_lines(&budget["session"]));
    lines.extend(
        budget["problems"]
            .items()
            .iter()
            .map(|problem| format!("- note: {}", str_of(problem))),
    );

    lines
}

/// The disk-backed session recording: size, compression and what the cap pruned.
fn session_lines(session: &Value) -> Vec<String> {
    if !session.truthy() {
        return Vec::new();
    }

    let compressed = if session["compressed"].truthy() {
        "zstd"
    } else {
        "uncompressed: libzstd missing"
    };
    let queued = session["queued_bytes"]
        .as_i128()
        .filter(|v| *v >= 0)
        .map_or_else(|| "unknown".into(), |bytes| format!("{bytes} B"));
    let mut lines = vec![format!(
        "- session recording: {} segments, {:.1} of {:.0} MiB on disk ({compressed}), \
         flush threshold {:.1} MiB, queued at status read {queued} (includes in-flight blocks), files in session-segments/ of this capture",
        str_of(&session["segments"]),
        session["disk_bytes"].f() / MIB,
        session["cap_bytes"].f() / MIB,
        session["ram_flush_bytes"].f() / MIB,
    )];

    if session["pruned_segments"].truthy() {
        lines.push(format!(
            "  - PRUNED: oldest {} segments ({:.1} MiB) dropped at the cap; nothing before \
             monotonic {} ns is recorded (raise profile-session-max)",
            str_of(&session["pruned_segments"]),
            session["pruned_bytes"].f() / MIB,
            str_of(&session["pruned_before_ns"]),
        ));
    }

    if session["dropped_blocks"].truthy() {
        lines.push(format!(
            "  - {} samples dropped: the disk writer fell behind",
            str_of(&session["dropped_samples"])
        ));
    }

    lines
}
