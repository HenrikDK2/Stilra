//! `## Scores` and `scores.json`: the gauges of a report mapped to the shared score areas
//! (`stilra-score` owns the table, weights and ranking).

use crate::files::atomic;
use crate::json::Value;
use std::io;
use std::path::Path;
use stilra_score::{Entry, Row, json, markdown, rank};

const RSS_MIB: f64 = 1024.0;
/// Fields that name what a nested gauge row belongs to.
const LABELS: [&str; 6] = ["client", "name", "phase", "library", "surface_id", "path"];

fn label_of(dict: &Value, inherited: &str) -> String {
    if dict.has("step") && dict.has("errno") {
        return [
            "step", "errno", "width", "height", "bytes", "format", "driver",
        ]
        .map(|field| format!("{field}={}", crate::py::repr(&dict[field])))
        .join(" ");
    }

    for field in LABELS {
        match &dict[field] {
            Value::Str(text) => return text.clone(),
            number if number.is_number() && field == "surface_id" => {
                return format!("surface {}", number.i());
            }
            _ => {}
        }
    }

    inherited.to_owned()
}

/// Every numeric leaf under `value` that an area scores; arrays add no path segment.
fn walk(path: &str, value: &Value, label: &str, rss: Option<f64>, out: &mut Vec<Entry>) {
    match value {
        Value::List(items) => items
            .iter()
            .for_each(|item| walk(path, item, label, rss, out)),
        Value::Dict(_) => {
            let label = label_of(value, label);

            for (key, child) in value.entries() {
                let at = if path.ends_with(':') {
                    format!("{path}{key}")
                } else {
                    format!("{path}.{key}")
                };
                walk(&at, child, &label, rss, out);
            }
        }
        number if number.is_number() => {
            out.extend(Entry::new(path, label, number.f(), rss));
        }
        _ => {}
    }
}

/// Process rows of `gauges.all` and `gauges.idle`; stilra-wm rows carry their RSS for the RAM
/// weight, every other process scores as `other`.
fn processes(gauges: &Value, out: &mut Vec<Entry>) {
    use std::fmt::Write;
    let (mut label, mut key) = (String::new(), String::new());

    for section in ["all", "idle"] {
        // Capture order is by score. Match like-named peers by PID order instead.
        let mut peers = std::collections::BTreeMap::new();
        let mut processes: Vec<_> = gauges[section]["processes"].items().iter().collect();
        processes.sort_by_key(|row| row["pid"].i());
        for row in processes {
            let wm = stilra_score::is_wm(row["name"].s());
            let role = if wm { "wm" } else { "other" };
            let name = if wm {
                "stilra-wm"
            } else {
                stilra_score::binary(row["name"].s())
            };
            let slot = peers.entry(name).or_insert(0usize);
            *slot += 1;
            let peer = format!("{name} #{slot}");
            label.clear();
            // Writing to a `String` cannot fail.
            write!(label, "{} ({})", row["name"].s(), row["pid"].i()).unwrap_or_default();
            let rss = wm.then(|| row["rss_kib"].f() / RSS_MIB);

            for (field, value) in row.entries().filter(|(_, value)| value.is_number()) {
                key.clear();
                // Writing to a `String` cannot fail.
                write!(key, "report:gauges.{section}.processes.{role}.{field}").unwrap_or_default();
                if let Some(mut entry) = Entry::new(&key, &label, value.f(), rss) {
                    entry.peer = Some(peer.clone());
                    out.push(entry);
                }
            }
        }
    }
}

/// The scored entries of one `report.json` (its `gauges`, profiler.json and memory snapshot).
pub fn entries(data: &Value) -> Vec<Entry> {
    let mut out = Vec::new();
    let gauges = &data["gauges"];
    processes(gauges, &mut out);

    for part in ["cache", "client"] {
        walk(
            &format!("report:gauges.{part}"),
            &gauges[part],
            part,
            None,
            &mut out,
        );
    }

    // The profiler and memory snapshot are stilra-wm's own, so its RSS sets their RAM weight.
    let rss = gauges["all"]["processes"]
        .items()
        .iter()
        .find(|row| stilra_score::is_wm(row["name"].s()))
        .map(|row| row["rss_kib"].f() / RSS_MIB);
    walk(
        "profiler:",
        &data["extras"]["profiler"],
        "profiler",
        rss,
        &mut out,
    );
    walk(
        "snapshot:",
        &data["extras"]["memory_snapshot"],
        "snapshot",
        rss,
        &mut out,
    );

    out
}

/// Rows of one capture or, with a peer, of both ranked by the lower score.
pub fn rows(data: &[&Value]) -> Vec<Row> {
    rank(&data.iter().map(|data| entries(data)).collect::<Vec<_>>())
}

/// The `## Scores` lines of `report.md`.
pub fn lines(data: &Value) -> Vec<String> {
    markdown(&rows(&[data]), &["this capture".to_owned()])
}

/// `scores.json` text for the captures named `names`.
pub fn table(data: &[&Value], names: &[String]) -> String {
    json(&rows(data), names)
}

/// `scores-pair.json` and `scores-pair.md` in `first`: both captures ranked by the lower score.
pub fn write_pair(first: &Path, second: &Path, one: &Value, two: &Value) -> io::Result<()> {
    let names = [first.display().to_string(), second.display().to_string()];
    let both = [one, two];
    atomic(first, "scores-pair.json", table(&both, &names).as_bytes())?;
    let mut text = markdown(&rows(&both), &names).join("\n");
    text.push('\n');

    atomic(first, "scores-pair.md", text.as_bytes())
}

#[cfg(test)]
mod tests;
