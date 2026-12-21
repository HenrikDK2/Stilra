//! Split a capture into activity episodes and price each by stage, surface and process
//!.

pub(crate) mod classify;

use crate::diag_stats::{Context, Stats, window_stats};
use crate::json::{Dict, Value};
use crate::obj;
use crate::py::round;

const BUCKET_NS: i64 = 500_000_000;
/// Label of time whose events the report does not have: neither idle nor active.
pub const UNKNOWN: &str = "events not analysed";

/// One merged episode: label, [begin, end) ns, detail and stats.
pub struct Episode {
    pub label: String,
    pub begin: i64,
    pub end: i64,
    pub detail: Value,
    pub stats: Stats,
}

impl Episode {
    /// The Python episode dict as findings embed it.
    pub fn to_value(&self) -> Value {
        obj! {
            "label" => self.label.as_str(),
            "begin" => self.begin,
            "end" => self.end,
            "detail" => self.detail.clone(),
            "stats" => self.stats.to_value(),
        }
    }
}

/// Return merged episodes: label, begin/end ns, stats, detail.
pub fn detect(context: &Context) -> Vec<Episode> {
    let mut merged: Vec<(String, i64, i64, Value)> = Vec::new();
    let mut previous = classify::Previous::default();
    let mut begin = context.start;

    while begin < context.end {
        let end = (begin + BUCKET_NS).min(context.end);
        let (label, detail) = if begin < context.events_from {
            (UNKNOWN.to_owned(), Value::Null)
        } else {
            let features = classify::features(context, begin, end);
            classify::classify(&features, &mut previous)
        };

        match merged.last_mut() {
            Some(last) if last.0 == label && last.3 == detail => last.2 = end,
            Some(last)
                if label.starts_with("focus switching")
                    && last.0.starts_with("focus switching") =>
            {
                last.2 = end
            }

            _ => merged.push((label, begin, end, detail)),
        }

        begin = end;
    }

    merged
        .into_iter()
        .map(|(label, begin, end, detail)| Episode {
            label,
            begin,
            end,
            detail,
            stats: window_stats(context, begin, end),
        })
        .collect()
}

fn ms(value: i64) -> f64 {
    round(value as f64 / 1e6, 2)
}

/// Cost summary of one episode for the report.
pub fn describe(context: &Context, episode: &Episode) -> Dict {
    let stats = &episode.stats;
    let seconds = stats.seconds;
    let cpu: i64 = stats.stages.values().map(|row| row.cpu).sum();
    let wait: i64 = stats.stages.values().map(|row| row.wait).sum();
    let mut commits: Vec<(&i128, &crate::diag_stats::Commit)> = stats.commits.iter().collect();
    // perf-ok: stable order matters (ties keep input order)
    commits.sort_by_key(|row| -row.1.total);
    let count: i64 = stats.commits.values().map(|row| row.count).sum();
    let by = |pick: fn(&crate::diag_stats::Stage) -> i64| -> Value {
        Value::Dict(
            stats
                .stages
                .iter()
                .filter(|(_, row)| pick(row) != 0)
                .map(|(key, row)| ((*key).to_owned(), Value::Float(ms(pick(row)))))
                .collect(),
        )
    };

    let top: Vec<Value> = commits
        .iter()
        .map(|(surface, row)| {
            let mut identity = context.identify(**surface);
            identity.set("commits", row.count);
            identity.set("total_ms", ms(row.total));
            identity.set(
                "cpu_percent",
                round(100.0 * row.total as f64 / 1e9 / seconds, 2),
            );
            identity
        })
        .collect();
    let mut dict = Dict::new();
    dict.insert("label", episode.label.as_str());
    dict.insert("start_s", (episode.begin - context.start) as f64 / 1e9);
    dict.insert("duration_s", seconds);
    dict.insert("main_thread_cpu_percent", 100.0 * stats.busy_cpu);
    dict.insert("frames_per_s", stats.frames as f64 / seconds);
    dict.insert("commits_per_s", count as f64 / seconds);
    dict.insert("cpu_ms_by_stage", by(|row| row.cpu));
    dict.insert("wait_ms_by_stage", by(|row| row.wait));
    dict.insert("cpu_ms", ms(cpu));
    dict.insert("wait_ms", ms(wait));
    dict.insert("top_surfaces", top);
    dict.insert("detail", episode.detail.clone());

    dict
}
