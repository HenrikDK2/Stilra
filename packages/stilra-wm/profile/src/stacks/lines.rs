//! `stacks.md`: the leading chains of the machine-readable stack report.

use crate::json::Value;
use crate::perf::splitlines;
use crate::py::str_of;

/// Windows listed here; stacks.evidence.json keeps every window.
const WINDOWS_SHOWN: usize = 20;

fn chain(frames: &Value) -> String {
    frames
        .items()
        .iter()
        .map(str_of)
        .collect::<Vec<_>>()
        .join(" → ")
}

/// The report lines of the leading chains.
fn stack_lines(document: &Value) -> Vec<String> {
    let mut lines = vec![String::new(), "## Function attribution".to_owned()];

    for (source, status) in document["coverage"].entries() {
        let reason = if status.has("reason") {
            str_of(&status["reason"])
        } else {
            String::new()
        };
        lines.push(format!(
            "- {source}: {} · {reason}",
            str_of(&status["status"])
        ));
    }

    let summary = &document["summary"];

    for row in summary["windows"].items().iter().take(WINDOWS_SHOWN) {
        let window = &row["window"];
        let label = format!(
            "{} frame {} input {}",
            str_of(&window["kind"]),
            str_of(&window["frame_id"]),
            str_of(&window["input_id"])
        );
        let cause = &window["args"]["cause"];

        let cause = if cause.truthy() {
            str_of(cause)
        } else {
            "unclassified".to_owned()
        };

        for thread in row["threads"].items() {
            let lead = &thread["stacks"][0];
            lines.push(format!(
                "- {label} · {cause} · {} tid {} · {} · {} ({} {})",
                str_of(&thread["component"]),
                str_of(&thread["tid"]),
                str_of(&thread["kind"]),
                chain(&lead["frames"]),
                str_of(&lead["weight"]),
                str_of(&thread["unit"]),
            ));
        }
    }

    let windows = summary["windows"].items().len();

    if windows > WINDOWS_SHOWN {
        lines.push(format!(
            "- {} more windows in stacks.evidence.json",
            windows - WINDOWS_SHOWN
        ));
    }

    for row in summary["submit_sites"].items().iter().take(20) {
        lines.push(format!(
            "- GPU submit {} · {}",
            str_of(&row["submit_id"]),
            str_of(&row["function"])
        ));
    }

    for row in summary["heap"]["processes"].items() {
        for stack in row["held_bytes"].items().iter().take(5) {
            lines.push(format!(
                "- PID {} retains {} bytes · {}",
                str_of(&row["pid"]),
                str_of(&stack["weight"]),
                chain(&stack["frames"])
            ));
        }
    }

    lines
}

/// The `stacks.md` text: one physical line per report line.
pub fn render(document: &Value) -> String {
    let mut text: String = stack_lines(document)
        .iter()
        .map(|line| splitlines(line).join(" "))
        .collect::<Vec<_>>()
        .join("\n");
    text.push('\n');

    text
}
