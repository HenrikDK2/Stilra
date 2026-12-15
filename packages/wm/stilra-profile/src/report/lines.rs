//! Markdown line builders shared by `report.md` sections.

use crate::analysis::frame_time;
use crate::json::Value;
use crate::py;

/// `—` for a missing value, else `value / divisor` with two decimals and `suffix`.
pub fn display(value: &Value, suffix: &str) -> String {
    scaled(value, 1.0, suffix)
}

/// [`display`] with a divisor (Python `display(value, divisor, suffix)`).
pub fn scaled(value: &Value, divisor: f64, suffix: &str) -> String {
    match value.as_f64() {
        None => "—".into(),
        Some(number) => format!("{:.2}{suffix}", number / divisor),
    }
}

/// `p50/p95/p99/max` in ms, or `—`.
pub fn percentiles(row: &Value) -> String {
    if row.is_null() {
        return "—".into();
    }

    ["p50", "p95", "p99", "max"]
        .iter()
        .map(|key| scaled(&row[*key], 1e6, ""))
        .collect::<Vec<_>>()
        .join("/")
}

pub fn output_lines(outputs: &Value) -> Vec<String> {
    let mut lines = vec![String::new(), "## Frames (p50/p95/p99/max in ms)".into()];

    for (output, row) in outputs.entries().take(16) {
        let misses: Vec<String> = row["miss_causes"]
            .entries()
            .map(|(cause, count)| format!("{cause} {}", py::str_of(count)))
            .collect();
        let misses = misses.join(", ");

        let causes = if misses.is_empty() {
            String::new()
        } else {
            format!(" ({misses})")
        };
        lines.push(format!(
            "- {output} · {} frames · {} misses{causes}",
            py::str_of(&row["frames"]),
            py::str_of(&row["missed"])
        ));
        lines.push(format!(
            "  · frame {} · input→photon {} · commit→photon {}",
            percentiles(&row["frame_ns"]),
            percentiles(&row["input_to_photon_ns"]),
            percentiles(&row["commit_to_photon_ns"])
        ));
        let stages: Vec<String> = row["stages_ns"]
            .entries()
            .filter(|(_, stats)| !stats.is_null())
            .map(|(stage, stats)| format!("{stage} {}", percentiles(stats)))
            .collect();
        lines.push(format!("  · {}", stages.join(" · ")));
    }

    lines
}

pub fn frame_line(frame: &Value) -> String {
    let stages: Vec<String> = frame["stages_ns"]
        .entries()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| format!("{key} {}", scaled(value, 1e6, "")))
        .collect();
    let apps: Vec<String> = frame["surfaces"]
        .items()
        .iter()
        .take(20)
        .map(|surface| {
            let app = if surface["app_id"].truthy() {
                py::str_of(&surface["app_id"])
            } else {
                "?".into()
            };

            let id = if surface.has("surface_id") {
                py::str_of(&surface["surface_id"])
            } else {
                "?".into()
            };
            format!("{app} #{id}")
        })
        .collect();
    let apps = if apps.is_empty() {
        "—".into()
    } else {
        apps.join(", ")
    };

    let reason = if frame["miss_reason"].truthy() {
        py::str_of(&frame["miss_reason"])
    } else {
        "no classified miss".into()
    };

    format!(
        "- {} #{} · {:.2} ms · {reason} · stages ms [{}] · surfaces {apps}",
        py::str_of(&frame["output"]),
        py::str_of(&frame["frame"]),
        frame_time(frame).f() / 1e6,
        stages.join(", ")
    )
}

pub fn process_line(row: &Value) -> String {
    let peak = &row["peak"];

    let split = if row["user_percent"].is_null() || row["system_percent"].is_null() {
        String::new()
    } else {
        format!(
            " (user {:.2}% · kernel {:.2}%)",
            row["user_percent"].f(),
            row["system_percent"].f()
        )
    };
    let seconds = &row["seconds_observed"];

    let faults = if !row["minor_faults"].is_null() && seconds.truthy() {
        format!(
            " · minor faults {} ({:.0}/s)",
            py::str_of(&row["minor_faults"]),
            row["minor_faults"].f() / seconds.f()
        )
    } else {
        String::new()
    };

    format!(
        "- {} ({}) · CPU {}{split} · wake proxy {}{faults} · run queue {} · \
         sampled peak PSS/USS/RSS {}/{}/{} MiB · GPU engine time {} · \
         observed resident client memory peak {} (nonexclusive)",
        py::str_of(&row["name"]),
        py::str_of(&row["pid"]),
        display(&row["cpu_percent"], "%"),
        display(&row["wakeups_per_s"], "/s"),
        scaled(&row["runqueue_ns"], 1e6, " ms"),
        scaled(&peak["pss_kib"], 1024.0, ""),
        scaled(&peak["uss_kib"], 1024.0, ""),
        scaled(&peak["rss_kib"], 1024.0, ""),
        scaled(&row["gpu_ns"], 1e6, " ms"),
        scaled(&peak["gpu_memory_bytes"], 1024.0 * 1024.0, " MiB"),
    )
}

pub fn session_lines(session: &Value) -> Vec<String> {
    let mut lines = vec![String::new(), "## Session".into()];

    for key in [
        "renderer",
        "gpu",
        "shm_import",
        "config",
        "version",
        "git_rev",
        "wayland_display",
        "os_release",
    ] {
        let value = &session[key];

        let text = if value.truthy() {
            py::str_of(value)
        } else {
            "—".into()
        };
        lines.push(format!("- {key} · {text}"));
    }

    if session.has("overwritten_events") {
        lines.push(format!(
            "- Ring · {} overwritten events",
            py::str_of(&session["overwritten_events"])
        ));
    }

    for output in session["outputs"].items().iter().take(16) {
        let refresh = scaled(&output["refresh_mhz"], 1000.0, " Hz");
        lines.push(format!(
            "- {} · {}×{} · {refresh} · scale {}",
            py::str_of(&output["name"]),
            py::str_of(&output["width"]),
            py::str_of(&output["height"]),
            py::str_of(&output["scale"])
        ));
    }

    let mut builds: Vec<String> = session["builds"]
        .items()
        .iter()
        .filter(|build| build["component"].s() != "wm")
        .map(|build| {
            format!(
                "{} {} ({})",
                py::str_of(&build["component"]),
                py::str_of(&build["version"]),
                py::str_of(&build["git_rev"])
            )
        })
        .collect();
    builds.sort();
    builds.dedup();

    if !builds.is_empty() {
        lines.push(format!("- Components · {}", builds.join(" · ")));
    }

    lines
}
