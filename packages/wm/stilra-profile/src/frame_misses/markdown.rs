//! Markdown section explaining why frames missed (frame_misses.py).

use crate::json::Value;
use crate::py;

pub fn markdown(summary: &Value) -> Vec<String> {
    let mut lines = vec![String::new(), "## Why frames missed".to_owned()];

    for (name, row) in summary.entries() {
        let grants: Vec<String> = row["wm_latency_grants"]
            .items()
            .iter()
            .map(py::str_of)
            .collect();
        let grants = if grants.is_empty() {
            "unknown".to_owned()
        } else {
            grants.join(", ")
        };
        lines.extend([
            String::new(),
            format!("### {name}"),
            String::new(),
            format!(
                "{} missed vblanks across {} frames.",
                py::str_of(&row["missed_vblanks"]),
                py::str_of(&row["frames"])
            ),
            format!(
                "WM CPU IDs {}. Linux scheduler policies {} (2 = SCHED_RR).",
                py::repr(&row["wm_cpus"]),
                py::repr(&row["wm_scheduler_policies"])
            ),
            format!("WM latency grants {grants}."),
        ]);

        if row["causes"].truthy() {
            lines.push(String::new());
            lines.push(
                "| Primary cause | Count | Vblank misses | Share | Oldest surfaces (frames) | \
                 Longest spans (frame) |"
                    .into(),
            );
            lines.push("|---|---:|---:|---:|---|---|".into());
        }

        for cause in row["causes"].items() {
            let surfaces: Vec<String> = cause["surfaces"]
                .items()
                .iter()
                .map(|pair| format!("{} ({})", py::str_of(&pair[0]), py::str_of(&pair[1])))
                .collect();
            let spans: Vec<String> = cause["spans"]
                .items()
                .iter()
                .map(|span| {
                    format!(
                        "{} {:.2} ms ({})",
                        py::str_of(&span[1]),
                        span[0].f() / 1e6,
                        py::str_of(&span[2])
                    )
                })
                .collect();
            lines.push(format!(
                "| {} | {} | {} | {} | {} | {} |",
                py::str_of(&cause["cause"]),
                py::str_of(&cause["count"]),
                py::str_of(&cause["missed_vblanks"]),
                py::percent(cause["share"].f(), 1),
                surfaces.join(", "),
                spans.join(", ")
            ));
        }

        if row["stages_ns"].truthy() {
            lines.extend([
                String::new(),
                "| Stage | Count | p50 ms | p99 ms | Max ms |".into(),
                "|---|---:|---:|---:|---:|".into(),
            ]);
        }

        for (stage, values) in row["stages_ns"].entries() {
            let percentiles: Vec<String> = ["p50", "p99", "max"]
                .iter()
                .map(|key| format!("{:.3}", values[*key].f() / 1e6))
                .collect();
            lines.push(format!(
                "| {stage} | {} | {} |",
                py::str_of(&values["samples"]),
                percentiles.join(" | ")
            ));
        }
    }

    lines
}
