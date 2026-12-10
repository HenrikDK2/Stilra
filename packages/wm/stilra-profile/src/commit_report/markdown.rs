//! Markdown section for the commit rate and wake summary (commit_report.py).

use crate::json::Value;
use crate::py;

fn turns_line(summary: &Value) -> String {
    let (per_frame, per_commit) = (&summary["turns_per_frame"], &summary["turns_per_commit"]);

    let frames = if per_frame.truthy() {
        format!(
            "{:.1} per presented frame ({} presented)",
            per_frame.f(),
            py::str_of(&summary["presented_frames"])
        )
    } else {
        "no presented frames".into()
    };

    let commits = if per_commit.truthy() {
        format!("{:.1} per client commit", per_commit.f())
    } else {
        "no client commits".into()
    };

    format!(
        "- Loop turns: {} · {frames} · {commits}",
        py::str_of(&summary["wakes"])
    )
}

fn ratio(value: &Value) -> String {
    if value.truthy() {
        format!("{:.2}", value.f())
    } else {
        "—".into()
    }
}

pub fn markdown(summary: &Value) -> Vec<String> {
    if !summary.truthy() {
        return Vec::new();
    }

    let tokens: Vec<String> = summary["wake_tokens"]
        .items()
        .iter()
        .take(5)
        .map(|row| {
            format!(
                "{} ({}) {:.0}/s",
                py::str_of(&row["source"]),
                py::str_of(&row["token"]),
                row["per_s"].f()
            )
        })
        .collect();
    let mut lines = vec![
        String::new(),
        "## Commit rate and wakes".into(),
        String::new(),
        format!(
            "- {:.0} commits/s vs {:.0} loop wakes/s · {} of {} wakes carried no client commit \
             (frame, GPU, timer or input wakes)",
            summary["commits_per_s"].f(),
            summary["wakes_per_s"].f(),
            py::str_of(&summary["wakes_without_commit"]),
            py::str_of(&summary["wakes"])
        ),
        turns_line(summary),
        format!("- Wakes by token: {}", tokens.join(", ")),
        String::new(),
        "| Surface | pid | Commits/s | Wakes | Commits/wake | Applied | Coalesced | Buffer | \
         Fenced | Subsurface (sync) | Held |"
            .into(),
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- | ---: | ---: | ---: |".into(),
    ];

    for row in summary["surfaces"].items() {
        let app = if row["app_id"].truthy() {
            py::str_of(&row["app_id"])
        } else {
            "?".into()
        };
        let mut kinds: Vec<(&crate::json::Key, &Value)> = row["kinds"].entries().collect();
        kinds.sort_by(|a, b| a.0.cmp(b.0));
        let kinds: Vec<String> = kinds
            .iter()
            .map(|(kind, count)| format!("{kind} {}", py::str_of(count)))
            .collect();
        let flags = &row["flags"];
        let flag = |name: &str| {
            if flags.has(name) {
                py::str_of(&flags[name])
            } else {
                "0".into()
            }
        };

        let pid = if row["pid"].truthy() {
            py::str_of(&row["pid"])
        } else {
            "—".into()
        };
        lines.push(format!(
            "| {} #{} | {pid} | {:.1} | {} | {} | {} | {} | {} | {} | {} ({}) | {} |",
            app.replace('|', "&#124;"),
            py::str_of(&row["surface_id"]),
            row["commits_per_s"].f(),
            py::str_of(&row["wakes"]),
            ratio(&row["commits_per_wake"]),
            py::str_of(&row["applied"]),
            py::str_of(&row["coalesced"]),
            kinds.join("/"),
            flag("fenced"),
            flag("subsurface"),
            flag("sync"),
            flag("held")
        ));
    }

    lines.push(String::new());
    lines.push("Per client: commits/s · loop wakes carrying a commit/s · commits/wake".into());

    for row in summary["clients"].items() {
        let pid = if row["pid"].truthy() {
            py::str_of(&row["pid"])
        } else {
            "?".into()
        };
        lines.push(format!(
            "- pid {pid} · {:.1} commits/s · {:.1} wakes/s · {} commits/wake · {} surfaces",
            row["commits_per_s"].f(),
            row["wakes_per_s"].f(),
            ratio(&row["commits_per_wake"]),
            py::str_of(&row["surfaces"])
        ));
    }

    lines
}
