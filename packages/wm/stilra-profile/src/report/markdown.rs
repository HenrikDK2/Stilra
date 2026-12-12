//! `report.md`: the owner's compact report, assembled from the section builders.

use super::lines::{display, frame_line, output_lines, percentiles, process_line, session_lines};
use crate::json::Value;
use crate::py;
use crate::{
    commit_report, extras, frame_misses, glance, gpu_clients, idle_budget, idle_motion,
    input_split, memory, pacing, repaint,
};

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

    if let span @ Value::Dict(_) = &data["session_span"] {
        lines.push(py::str_of(&span["line"]));
        lines.extend(span["lines"].items().iter().map(py::str_of));
    }

    lines.push(String::new());
    lines.extend(glance::markdown(&data["diagnosis"]));
    lines.extend(input_split::markdown(&data["input_split"]));
    lines.extend(idle_budget::markdown(&data["idle_budget"]));
    lines.extend(idle_budget::shm_routes::markdown(&data["shm_routes"]));
    lines.extend(idle_motion::markdown(&data["idle_motion"]));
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

fn keyboard(data: &Value, lines: &mut Vec<String>) {
    let attribution = &data["attribution"];
    let keyboard = &attribution["keyboard_input"];

    if keyboard["rendered_candidates"].truthy() {
        lines.push(String::new());
        lines.push(format!(
            "## Keyboard ({} inferred frame matches)",
            py::str_of(&keyboard["rendered_candidates"])
        ));
        lines.push(format!(
            "- Delivery→commit {} ms · dispatch→present {} ms",
            percentiles(&keyboard["delivery_to_commit_ns"]),
            percentiles(&keyboard["dispatch_to_present_ns"])
        ));
    }

    for (stream, timing) in attribution["capture_ns_by_stream"].entries().take(12) {
        lines.push(format!(
            "- Capture stream {stream} · copy {} ms · worker {} ms",
            percentiles(&timing["copy_ns"]),
            percentiles(&timing["worker_ns"])
        ));
    }
}

fn by_commits(rows: &Value) -> Vec<&Value> {
    let mut rows: Vec<&Value> = rows.items().iter().collect();
    rows.sort_by(|a, b| crate::num::cmp(&b["commits"], &a["commits"]));

    rows
}

fn apps_and_surfaces(data: &Value, lines: &mut Vec<String>) {
    lines.push(String::new());
    lines.push("## Apps and surfaces (applied commits/s and latency in ms)".into());

    for row in by_commits(&data["apps"]).into_iter().take(16) {
        lines.push(format!(
            "- {} · {} · {}",
            py::str_of(&row["app_id"]),
            display(&row["commits_per_s"], ""),
            percentiles(&row["commit_to_photon_ns"])
        ));
    }

    let identities = &data["diagnosis"]["surfaces"];

    for row in by_commits(&data["surfaces"]).into_iter().take(24) {
        let who = identities.get(&py::str_of(&row["surface_id"]));

        let label = if who["label"].truthy() {
            py::str_of(&who["label"])
        } else {
            let app = if row["app_id"].truthy() {
                py::str_of(&row["app_id"])
            } else {
                "?".into()
            };
            format!("{app} #{}", py::str_of(&row["surface_id"]))
        };

        let exe = if who["exe"].truthy() {
            format!(" · {}", py::str_of(&who["exe"]))
        } else {
            String::new()
        };
        lines.push(format!(
            "- {label}{exe} · {} · {}",
            display(&row["commits_per_s"], ""),
            percentiles(&row["commit_to_photon_ns"])
        ));
    }
}

fn idle(data: &Value, lines: &mut Vec<String>) {
    let idle = &data["idle"];

    let basis = if idle["basis"].truthy() {
        py::str_of(&idle["basis"])
    } else {
        "unavailable".into()
    };
    lines.push(String::new());
    lines.push(format!(
        "## Idle ({} gaps of at least 2 s, {basis})",
        idle["periods"].len()
    ));

    for row in idle["sources"].items().iter().take(20) {
        lines.push(format!(
            "- {} ({}) · {} voluntary context switches",
            py::str_of(&row["name"]),
            py::str_of(&row["pid"]),
            display(&row["wakeups_per_s"], "/s")
        ));
    }

    if idle["sources"].items().is_empty() {
        lines.push("No full sampling intervals inside measured idle gaps.".into());
    }

    if data["hot_functions"].truthy() {
        lines.push(String::new());
        lines.push("## perf hot functions".into());
        lines.extend(
            data["hot_functions"]
                .items()
                .iter()
                .map(|row| format!("- {}", py::str_of(row))),
        );
    }
}

/// The whole `report.md` text.
pub fn markdown(data: &Value) -> String {
    let mut lines = Vec::new();
    head(data, &mut lines);
    notes(data, &mut lines);
    lines.extend(session_lines(&data["session"]));
    lines.extend(repaint::markdown(&data["cadence"], &data["surface_paths"]));
    lines.extend(pacing::markdown(&data["pacing"]));
    lines.extend(output_lines(&data["outputs"]));
    // `phases` (guided scenarios) is dropped: always empty, it printed nothing.
    lines.extend(frame_misses::markdown(&data["frame_misses"]));
    lines.push(String::new());
    lines.push("## Worst frames".into());
    lines.extend(data["worst_frames"].items().iter().map(frame_line));
    lines.push(String::new());
    lines.push("## Processes".into());
    lines.extend(data["processes"].items().iter().take(24).map(process_line));
    lines.extend(memory::markdown(&data["memory"]));
    lines.extend(extras::markdown(&data["extras"]));
    lines.extend(commit_report::markdown(&data["commit_rate"]));
    keyboard(data, &mut lines);
    apps_and_surfaces(data, &mut lines);
    lines.extend(gpu_clients::markdown(data));
    idle(data, &mut lines);

    let mut text: String = lines
        .iter()
        .map(|line| split_lines(line).join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');

    text
}
