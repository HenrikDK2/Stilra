//! report.md GPU sections (gpu_clients.markdown).

use crate::json::Value;
use crate::{num, py, surface_report};
use std::collections::HashSet;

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

fn passes(data: &Value, lines: &mut Vec<String>) {
    let passes = &data["gpu_passes"];

    if !passes.truthy() {
        return;
    }

    lines.extend(
        [
            "",
            "## Vulkan passes",
            "",
            "| Pass | p50 ms | p99 ms | GPU share |",
            "| --- | ---: | ---: | ---: |",
        ]
        .map(str::to_owned),
    );
    let mut ordered: Vec<(&crate::json::Key, &Value)> = passes.entries().collect();
    ordered.sort_by(|a, b| num::cmp(&b.1["share_percent"], &a.1["share_percent"]));

    for (stage, stats) in ordered {
        lines.push(format!(
            "| {stage} | {:.3} | {:.3} | {:.1}% |",
            stats["p50"].f() / 1e6,
            stats["p99"].f() / 1e6,
            stats["share_percent"].f()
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

fn costly(data: &Value, lines: &mut Vec<String>) {
    let clients = data["costly_clients"].items();

    if clients.is_empty() {
        return;
    }

    lines.extend(
        [
            "",
            "## Costly clients",
            "",
            "Ranked by compositor span time plus attributed GPU time.",
            "",
            "| Surface | wm CPU ms | GPU ms | Commits/s | Steady-state warnings |",
            "| --- | ---: | ---: | ---: | --- |",
        ]
        .map(str::to_owned),
    );
    let warned = |row: &&Value| row["warnings"].truthy();
    let mut top: HashSet<String> = clients
        .iter()
        .filter(warned)
        .map(|row| py::repr(&row["surface_id"]))
        .collect();
    top.extend(
        clients
            .iter()
            .filter(|row| !warned(row))
            .take(24)
            .map(|row| py::repr(&row["surface_id"])),
    );

    for row in clients {
        if !top.contains(&py::repr(&row["surface_id"])) {
            continue;
        }

        let app = if row["app_id"].truthy() {
            py::str_of(&row["app_id"])
        } else {
            "?".to_owned()
        };
        let warnings: Vec<String> = row["warnings"].items().iter().map(py::str_of).collect();

        let warnings = if warnings.is_empty() {
            "—".to_owned()
        } else {
            warnings.join(", ")
        };
        lines.push(format!(
            "| {} #{} | {:.3} | {:.3} | {:.1} | {warnings} |",
            app.replace('|', "&#124;"),
            py::str_of(&row["surface_id"]),
            row["wm_cpu_ns"].f() / 1e6,
            row["gpu_ns"].f() / 1e6,
            row["per_second"]["commit"].f(),
        ));
    }
}

pub fn markdown(data: &Value) -> Vec<String> {
    let mut lines = Vec::new();
    outliers(data, &mut lines);
    passes(data, &mut lines);
    clocks(data, &mut lines);
    costly(data, &mut lines);
    lines.extend(surface_report::markdown(data));

    lines
}
