//! report.md GPU sections (gpu_clients.markdown).

use crate::json::Value;
use crate::{py, surface_report};

fn outliers(data: &Value, lines: &mut Vec<String>) {
    let outliers = &data["gpu_job_outliers"];

    if !outliers.truthy() {
        return;
    }

    lines.extend(["", "## GPU job outliers", ""].map(str::to_owned));

    for (stage, record) in outliers.entries() {
        let site = &record["args"]["submit_site"];

        let site = if site.truthy() {
            py::str_of(site)
        } else {
            "submit site unavailable".to_owned()
        };
        lines.push(format!(
            "- {stage} · {:.3} ms · {site}",
            record["duration_ns"].f() / 1e6
        ));
    }
}

fn clocks(data: &Value, lines: &mut Vec<String>) {
    for (device, groups) in data["gpu_clocks"].entries() {
        lines.extend([String::new(), format!("## GPU clocks ({device})")]);

        for (group, row) in groups.entries() {
            let clocks: Vec<String> = ["core_mhz", "memory_mhz"]
                .iter()
                .filter(|key| row[**key].truthy())
                .map(|key| {
                    format!(
                        "{} {} MHz",
                        key.trim_end_matches("_mhz"),
                        py::str_of(&row[*key]["p50"])
                    )
                })
                .collect();
            let clocks = if clocks.is_empty() {
                "clock unavailable".to_owned()
            } else {
                clocks.join(", ")
            };
            lines.push(format!(
                "- {group} frames ({}) · median {clocks}",
                py::str_of(&row["frames"])
            ));
        }
    }
}

pub fn markdown(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    outliers(data, &mut lines);
    clocks(data, &mut lines);
    lines.extend(surface_report::markdown(data));

    lines
}
