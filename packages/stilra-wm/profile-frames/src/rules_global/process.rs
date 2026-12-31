//! Memory growth, process CPU and profiler overhead rules.

use super::MIB;
use crate::diag_stats::{Context, Ordered};
use crate::episodes::Episode;
use crate::json::{Dict, Value};
use crate::num;
use crate::obj;
use crate::py::{comma, comma_f, repr, round, round0, str_of};
use crate::rule_text::{
    COLLECTOR_CPU_PERCENT, EVENTS_PER_S, Finding, GROWTH_MIN_MIB, GROWTH_MIN_PERCENT,
    GROWTH_MIN_SECONDS, PROCESS_CPU_CORE_PERCENT,
};

// Memory the profiler itself holds while recording: ring pages fault in as events arrive, so a
// process's PSS grows by them. That is recording cost, not a leak; see `profiler-overhead`.
const PROFILER_OWN: &str = "Profiler rings resident";

/// MiB of profiler ring growth of process `pid` over the capture.
fn profiler_own_mib(data: &Value, pid: &Value, started: &Value) -> f64 {
    let rows = data["memory"]["owners"].items().iter().filter(|row| {
        row["pid"] == *pid
            && row["process_start_ticks"] == *started
            && row["source"].s() == PROFILER_OWN
    });
    num::sum(rows.map(|row| &row["growth"])).f() / MIB
}

/// `(pid, name, (mono ns, PSS MiB) samples)`.
type Series<'a> = (&'a Value, &'a Value, &'a Value, Vec<(i64, f64)>);
/// `(pid, name, first (mono ns, process), last (mono ns, process))`.
type Span<'a> = (&'a Value, &'a Value, (i64, &'a Value), (i64, &'a Value));

fn key_of(process: &Value) -> String {
    format!(
        "{}\0{}\0{}",
        repr(&process["pid"]),
        repr(&process["name"]),
        repr(&process["started"])
    )
}

/// The larger or smaller float: the first unless the second is
/// strictly beyond.
fn py_max(first: f64, second: f64) -> f64 {
    if second > first { second } else { first }
}

fn py_min(first: f64, second: f64) -> f64 {
    if second < first { second } else { first }
}

pub fn memory_growth(
    context: &Context,
    data: &Value,
    _episodes: &[Episode],
    _values: &[Value],
) -> Vec<Dict> {
    let mut series: Ordered<String, Series> = Ordered::default();

    for sample in context.samples {
        for process in sample["processes"].items() {
            if !process["pss_kib"].is_null() {
                let row = series.entry(key_of(process), || {
                    (
                        &process["pid"],
                        &process["name"],
                        &process["started"],
                        Vec::new(),
                    )
                });
                row.3
                    .push((sample["mono_ns"].i(), process["pss_kib"].f() / 1024.0));
            }
        }
    }

    let mut found = Vec::new();

    for (pid, name, started, rows) in series.values() {
        let (first, last) = (rows[0], rows[rows.len() - 1]);
        let seconds = (last.0 - first.0) as f64 / 1e9;
        let own = py_max(0.0, profiler_own_mib(data, pid, started));
        let total = last.1 - first.1;
        let growth = total - py_min(own, py_max(total, 0.0));
        let base = if 1.0 > first.1 { 1.0 } else { first.1 };

        if rows.len() >= 3
            && seconds >= GROWTH_MIN_SECONDS
            && growth >= GROWTH_MIN_MIB
            && 100.0 * growth / base >= GROWTH_MIN_PERCENT
        {
            let rings = if own >= 1.0 {
                format!(", not counting {own:.0} MiB of profiler rings")
            } else {
                String::new()
            };
            let symptom = format!(
                "{} ({}) PSS grew {growth:.0} MiB in {seconds:.0} s ({:.0} to {:.0} MiB){rings}",
                str_of(name),
                str_of(pid),
                first.1,
                last.1,
            );
            let numbers = obj! {
                "growth_mib" => round(growth, 1),
                "profiler_own_mib" => round(own, 1),
                "seconds" => round(seconds, 1),
            };

            found.push(
                Finding::new("memory-growth", 1, 0, symptom, numbers)
                    .culprit(
                        obj! { "process" => *name, "pid" => *pid,"process_start_ticks"=>*started },
                    )
                    .make(),
            );
        }
    }

    found
}

/// Split CPU across processes from the rolling or timed resource samples.
pub fn process_cpu(
    context: &Context,
    _data: &Value,
    _episodes: &[Episode],
    _values: &[Value],
) -> Vec<Dict> {
    let ticks = context.capture["clock_ticks"].f();
    let mut spans: Ordered<String, Span> = Ordered::default();

    for sample in context.samples {
        let mono = sample["mono_ns"].i();

        for process in sample["processes"].items() {
            let row = spans.entry(key_of(process), || {
                (
                    &process["pid"],
                    &process["name"],
                    (mono, process),
                    (mono, process),
                )
            });
            row.3 = (mono, process);
        }
    }

    let cpu = |process: &Value| num::add(&process["utime"], &process["stime"]);
    // (pid, name, % of a core, seconds, kernel % of a core)
    let mut ranked: Vec<(&Value, &Value, f64, f64, f64)> = Vec::new();

    for (pid, name, (begin, before), (end, after)) in spans.values() {
        let seconds = (end - begin) as f64 / 1e9;
        let spent = num::sub(&cpu(after), &cpu(before));

        if seconds >= 2.0 && spent.f() >= 0.0 {
            let share = |used: &Value| num::mul(&Value::Int(100), used).f() / ticks / seconds;
            let kernel = num::sub(&after["stime"], &before["stime"]);
            ranked.push((pid, name, share(&spent), seconds, share(&kernel).max(0.0)));
        }
    }

    // perf-ok: stable order matters (ties keep input order)
    ranked.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    let split: Vec<String> = ranked
        .iter()
        .take(5)
        .map(|row| format!("{} {:.0}%", str_of(row.1), row.2))
        .collect();
    let split = split.join(" · ");

    ranked
        .iter()
        .filter(|row| row.2 >= PROCESS_CPU_CORE_PERCENT)
        .map(|&(pid, name, percent, seconds, kernel)| {
            let symptom = format!(
                "{} ({}) used {percent:.0}% of a core (kernel {kernel:.0}%); split: {split}",
                str_of(name),
                str_of(pid)
            );
            let numbers = obj! {
                "core_percent" => round(percent, 1),
                "kernel_percent" => round(kernel, 1),
                "seconds" => round(seconds, 1),
            };

            Finding::new("process-cpu", 1, 0, symptom, numbers)
                .culprit(obj! { "process" => name, "pid" => pid })
                .make()
        })
        .collect()
}

fn thousands(value: &Value) -> String {
    match value {
        Value::Float(number) => comma_f(*number, 1),
        other => other.as_i64().map_or_else(|| str_of(other), comma),
    }
}

pub fn profiler_overhead(
    context: &Context,
    data: &Value,
    _episodes: &[Episode],
    _values: &[Value],
) -> Vec<Dict> {
    let capture = &data["capture"];
    let overwritten = data["overwritten_events"]["wm.trace.json"].clone();

    let overwritten = if overwritten.truthy() {
        overwritten
    } else {
        Value::Int(0)
    };
    let dropped = num::sum(
        data["dropped_events"]
            .entries()
            .map(|(_, value)| value)
            .filter(|value| value.is_int() || value.as_bool().is_some()),
    );
    let count = context.spans.len() + context.instant_count();
    let events = count as f64 / (capture["duration_ns"].f() / 1e9).max(1e-9);
    let cpu = capture["collector_cpu_percent"].clone();
    let cpu = if cpu.truthy() { cpu } else { Value::Int(0) };
    let mut reasons = Vec::new();

    if overwritten.truthy() {
        reasons.push(format!("ring overwrote {} events", thousands(&overwritten)));
    }

    if dropped.truthy() {
        reasons.push(format!("{} events dropped", thousands(&dropped)));
    }

    if cpu.f() >= COLLECTOR_CPU_PERCENT {
        reasons.push(format!("collector used {:.2}% of a core", cpu.f()));
    }

    if events >= EVENTS_PER_S {
        reasons.push(format!("{} retained events/s", comma_f(events, 0)));
    }

    if reasons.is_empty() {
        return Vec::new();
    }

    let numbers = obj! {
        "overwritten" => overwritten,
        "dropped" => dropped,
        "collector_cpu_percent" => cpu,
        "events_per_s" => round0(events),
    };

    vec![
        Finding::new(
            "profiler-overhead",
            0,
            0,
            format!("profiler: {}", reasons.join(", ")),
            numbers,
        )
        .culprit(obj! { "process" => "profiler" })
        .make(),
    ]
}
