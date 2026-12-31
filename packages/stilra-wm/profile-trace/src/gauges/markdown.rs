//! The Gauges section of `report.md`.

use crate::json::Value;
use crate::py::{comma_f, str_of};

fn cell(value: &Value, digits: usize) -> String {
    value
        .as_f64()
        .map_or("-".into(), |number| comma_f(number, digits))
}

fn table(title: &str, data: &Value, lines: &mut Vec<String>) {
    lines.push(format!("### {title}"));
    lines.push("| process | pid | score | CPU % | wakeups/s | RSS MiB | PSS MiB | RSS MiB/min | minor/s | major/s | written MiB/h | write calls/s |".into());
    lines.push("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|".into());

    for row in data["processes"].items() {
        let mib = |key: &str, scale: f64| {
            row[key]
                .as_f64()
                .map(|number| number / scale)
                .map_or("-".into(), |n| comma_f(n, 1))
        };
        lines.push(format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            str_of(&row["name"]),
            row["pid"].i(),
            cell(&row["score"], 2),
            cell(&row["cpu_percent"], 2),
            cell(&row["wakeups_per_s"], 1),
            mib("rss_kib", 1024.0),
            mib("pss_kib", 1024.0),
            row["rss_slope_kib_per_min"]
                .as_f64()
                .map_or("-".into(), |n| comma_f(n / 1024.0, 3)),
            cell(&row["minor_faults_per_s"], 1),
            cell(&row["major_faults_per_s"], 2),
            mib("write_bytes_per_hour", 1_048_576.0),
            cell(&row["write_syscalls_per_s"], 1),
        ));
    }
}

pub fn markdown(gauges: &Value) -> Vec<String> {
    if !gauges.truthy() {
        return Vec::new();
    }

    let mut lines = vec![String::new(), "## Gauges".into()];
    let idle = &gauges["idle"];

    if idle["available"].as_bool() == Some(true) {
        lines.push(format!(
            "Idle window {} s; wm event-loop wakeups {}/s. fsync counts are unavailable in /proc/PID/io.",
            cell(&idle["window_s"], 1), cell(&idle["wm_wakeups_per_s"], 1)
        ));
        table("Idle cost per process", idle, &mut lines);

        for source in idle["sources"].items() {
            let names: Vec<String> = source["sources"]
                .items()
                .iter()
                .map(|row| format!("{} {}/s", str_of(&row["name"]), cell(&row["per_s"], 1)))
                .collect();
            lines.push(format!(
                "- {} (pid {}): {} timer programming attempts; sources {}",
                str_of(&source["component"]),
                source["pid"].i(),
                source["timer_arms"].i(),
                names.join(", ")
            ));
        }
    } else {
        lines.push(format!(
            "Idle cost unavailable: {}.",
            str_of(&idle["reason"])
        ));
    }

    table("Whole capture per process", &gauges["all"], &mut lines);
    let cache = &gauges["cache"];

    if cache["available"].as_bool() == Some(true) {
        lines.push(format!(
            "Cache directory {} B, growth {} B/h.",
            cache["bytes"].i(),
            cell(&cache["growth_bytes_per_hour"], 0)
        ));
    }

    let client = &gauges["client"];

    if client["available"].as_bool() == Some(true) {
        lines.push(format!(
            "Clients: {} composed frames/s; direct scanout hit rate {}; extra copies per frame {}.",
            cell(&client["composed_frames_per_s"], 1),
            cell(&client["direct_scanout_hit_rate"], 3),
            cell(&client["extra_copies_per_frame"], 3)
        ));

        for row in client["clients"].items() {
            lines.push(format!(
                "- surface {}: {} commits/s",
                row["surface_id"].i(),
                cell(&row["commits_per_s"], 1)
            ));
        }
    }

    lines
}
