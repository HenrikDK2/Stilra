//! `report.md`: the owner's compact report, assembled from the section builders.

use crate::json::Value;
use crate::py;
use crate::{extras, gauges, glance, gpu_clients, idle_budget, idle_motion, memory};

/// Python `str.splitlines()` separators.
fn split_lines(line: &str) -> Vec<&str> {
    let separators = [
        '\n', '\r', '\u{b}', '\u{c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}',
        '\u{2029}',
    ];
    let mut parts = Vec::new();
    let mut rest = line;

    while let Some(index) = rest.find(separators) {
        parts.push(&rest[..index]);
        let width = rest[index..].chars().next().map_or(1, char::len_utf8);

        let skip = if rest[index..].starts_with("\r\n") {
            2
        } else {
            width
        };
        rest = &rest[index + skip..];
    }

    if !rest.is_empty() {
        parts.push(rest);
    }

    parts
}

fn head(data: &Value, lines: &mut Vec<String>) {
    let capture = &data["capture"];
    lines.push("# Stilra profile".into());
    lines.push(String::new());
    lines.push(format!(
        "{:.2} s · collector {:.3}% of one CPU during sampling",
        capture["duration_ns"].f() / 1e9,
        capture["collector_cpu_percent"].f()
    ));

    if capture["workload"].truthy() {
        lines.push(format!("Workload: {}", py::str_of(&capture["workload"])));
    }

    lines.push(
        "This report shows the top rows of each table. report.json and scores.json hold every entry."
            .into(),
    );

    if let span @ Value::Dict(_) = &data["session_span"] {
        lines.push(py::str_of(&span["line"]));
        lines.extend(span["lines"].items().iter().map(py::str_of));
    }

    lines.push(String::new());
    lines.extend(glance::markdown(&data["diagnosis"]));
    lines.extend(idle_budget::markdown(&data["idle_budget"]));
    lines.extend(idle_budget::shm_routes::markdown(&data["shm_routes"]));
    lines.extend(idle_motion::markdown(&data["idle_motion"]));
    lines.extend(gauges::markdown(&data["gauges"]));
    lines.extend(crate::scores::lines(data));
    lines.extend(crate::work::markdown(&data["work_costs"]));
    lines.push(String::new());
    lines.push("## Findings".into());
    lines.extend(
        data["findings"]
            .items()
            .iter()
            .take(12)
            .map(|row| format!("- {}", py::str_of(&row["evidence"]))),
    );
}

fn notes(data: &Value, lines: &mut Vec<String>) {
    let capture = &data["capture"];
    let frame_coverage = &data["coverage"]["frames"];
    let complete = frame_coverage["status"].s() == "complete";

    if !complete {
        lines.push(format!(
            "- Frame evidence {}: {}.",
            py::str_of(&frame_coverage["status"]),
            py::str_of(&frame_coverage["reason"])
        ));
    }

    if data["findings"].items().is_empty() && complete {
        lines
            .push("No classified deadline misses or dominant compose stages were observed.".into());
    }

    if capture["trigger"].truthy() {
        lines.push(String::new());
        lines.push(format!(
            "Capture trigger: {}",
            py::str_of(&capture["trigger"])
        ));
    }

    let loss: i64 = data["dropped_events"]
        .entries()
        .filter_map(|(_, value)| match value {
            Value::Int(number) => Some(*number),
            Value::Bool(flag) => Some(i64::from(*flag)),
            _ => None,
        })
        .sum();

    if loss != 0 {
        lines.push(format!(
            "- Trace dropped {loss} events. Frame and latency coverage may be incomplete."
        ));
    }

    let overwritten = data["overwritten_events"]["wm.trace.json"].i();

    if overwritten != 0 {
        lines.push(format!(
            "- Compositor ring overwrote {} events. Rates cover retained presents.",
            py::comma(overwritten)
        ));
    }

    for (pid, reason) in capture["missing_component_dumps"].entries().take(10) {
        lines.push(format!(
            "- Component trace unavailable for PID {pid} ({})",
            py::str_of(reason)
        ));
    }
}

/// The whole `report.md` text.
pub fn markdown(data: &Value) -> String {
    let mut lines = Vec::new();
    head(data, &mut lines);
    notes(data, &mut lines);
    lines.extend(memory::markdown(&data["memory"]));
    lines.extend(extras::markdown(&data["extras"]));
    lines.extend(gpu_clients::markdown(data));

    let mut text: String = lines
        .iter()
        .map(|line| split_lines(line).join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');

    text
}
