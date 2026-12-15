//! "At a glance", "Episodes" and "Missing evidence" report.md sections of glance.py.

use crate::json::Value;
use crate::py::str_of;

fn line(finding: &Value) -> String {
    let entries: Vec<String> = finding["entries"].items().iter().map(str_of).collect();

    let entry = if entries.is_empty() {
        "none mapped".to_owned()
    } else {
        entries.join("; ")
    };

    format!(
        "{}. {}. Entry: {entry}. Class: {}. Fix: {}",
        str_of(&finding["rank"]),
        str_of(&finding["symptom"]),
        str_of(&finding["class"]),
        str_of(&finding["fix"]),
    )
}

fn episode_line(row: &Value) -> String {
    let who = match row["top_surfaces"].items().first() {
        Some(top) => format!(
            " · top {} {}% commit elapsed",
            str_of(&top["label"]),
            str_of(&top["cpu_percent"])
        ),
        None => String::new(),
    };

    let procs = if row["processes"].truthy() {
        let parts: Vec<String> = row["processes"]
            .items()
            .iter()
            .take(3)
            .map(|p| format!("{} {}%", str_of(&p["name"]), str_of(&p["cpu_percent"])))
            .collect();
        format!(" · {}", parts.join(", "))
    } else {
        String::new()
    };

    format!(
        "- {:.1}+{:.1} s {} · {:.0}% · {:.0}/s · {:.0}/s · {:.0} | {:.0}{who}{procs}",
        row["start_s"].f(),
        row["duration_s"].f(),
        str_of(&row["label"]),
        row["main_thread_cpu_percent"].f(),
        row["frames_per_s"].f(),
        row["commits_per_s"].f(),
        row["cpu_ms"].f(),
        row["wait_ms"].f(),
    )
}

pub fn markdown(diagnosis: &Value) -> Vec<String> {
    let findings = diagnosis["findings"].items();
    let mut lines = vec!["## At a glance".to_owned()];
    lines.extend(findings.iter().take(8).map(line));

    if findings.is_empty() {
        lines.push(
            "No waste class crossed its threshold (docs/reference/profiler-rules.md).".into(),
        );
    }

    lines.extend(super::hotspots::markdown(&diagnosis["hotspots"]));

    lines.extend([
        String::new(),
        "## Episodes (handler elapsed % · frames/s · commits/s · work ms | wait ms)".into(),
        "Work and waits use main-thread elapsed self time, including descheduling. Process percentages use sampled CPU."
            .into(),
    ]);
    lines.extend(
        diagnosis["episodes"]
            .items()
            .iter()
            .take(14)
            .map(episode_line),
    );
    lines.extend([String::new(), "## Missing evidence".into()]);
    lines.extend(diagnosis["missing_evidence"].items().iter().map(|row| {
        format!(
            "- {} → {}",
            str_of(&row["missing"]),
            str_of(&row["capture_flag"])
        )
    }));

    lines
}
