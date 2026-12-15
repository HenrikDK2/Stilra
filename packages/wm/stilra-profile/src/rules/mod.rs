//! Rules for known waste classes (rules.py). Thresholds are documented in
//! docs/reference/profiler-rules.md.

mod rate;

use crate::diag_stats::{Commit, Context, Stats};
use crate::json::{Dict, Value};
use crate::obj;
use crate::py::{round, round0};
use crate::rule_text::{
    COMMIT_MEAN_NS, COMMIT_MIN_CORE_PERCENT, COMMIT_MIN_COUNT, FULL_DAMAGE_MIN_PX,
    FULL_DAMAGE_SHARE, Finding, UPLOAD_FULL_SHARE, place,
};

use crate::spanmap;

/// The span of time a window rule judges: the whole capture or one episode.
pub struct Window<'s> {
    pub begin: i64,
    pub end: i64,
    pub stats: &'s Stats,
}

pub type Rule = fn(&Context, &Window, Option<&Value>) -> Vec<Dict>;

pub const WINDOW_RULES: &[Rule] = &[
    main_thread_copy,
    full_damage,
    rate::overdraw,
    rate::commit_storm,
    rate::frame_callback_rate,
    rate::compose_cost,
];

fn copy_numbers(
    stats: &Stats,
    row: &Commit,
    buffer: Option<&Dict>,
    share: Option<f64>,
    refresh: Option<f64>,
) -> Value {
    let mean = row.total as f64 / row.count as f64;
    let core = (100 * row.total) as f64 / 1e9 / stats.seconds;
    let field = |key: &str| {
        buffer
            .and_then(|buffer| buffer.get(key))
            .cloned()
            .unwrap_or_default()
    };

    let kind = buffer
        .and_then(|buffer| buffer.get("kind"))
        .cloned()
        .unwrap_or_else(|| Value::from("unknown"));
    let bytes =
        buffer.map(|buffer| round0(4.0 * buffer.get("mean_damage_px").map_or(0.0, Value::f)));
    obj! {
        "commits" => row.count,
        "mean_ms" => round(mean / 1e6, 2),
        "max_ms" => round(row.max as f64 / 1e6, 2),
        "total_ms" => round(row.total as f64 / 1e6, 1),
        "core_percent" => round(core, 1),
        "main_thread_percent" => round(100.0 * stats.busy_cpu, 1),
        "share_of_main_thread" => share.map(|share| round(share, 0)),
        "buffer" => kind,
        "buffer_px" => field("area_px"),
        "mean_damage_px" => field("mean_damage_px"),
        "damage_bytes_per_commit" => bytes,
        "refresh_hz" => refresh,
    }
}

fn main_thread_copy(context: &Context, window: &Window, episode: Option<&Value>) -> Vec<Dict> {
    let stats = window.stats;
    let refresh = context.refresh_hz();
    let mut found = Vec::new();

    for (surface, row) in stats.commits.iter() {
        let mean = row.total as f64 / row.count as f64;
        let core = (100 * row.total) as f64 / 1e9 / stats.seconds;

        if (row.count as f64) < COMMIT_MIN_COUNT
            || mean < COMMIT_MEAN_NS
            || core < COMMIT_MIN_CORE_PERCENT
        {
            continue;
        }

        let buffer = stats
            .buffers
            .get(surface)
            .map(crate::diag_stats::Buffer::to_dict);
        let kind = stats
            .buffers
            .get(surface)
            .map_or("unknown", |buffer| buffer.kind);
        let who = context.identify(*surface);
        let share = (stats.busy_ns != 0).then(|| (100 * row.total) as f64 / stats.busy_ns as f64);
        let mut names = vec!["client-commit"];

        if kind == "dmabuf" {
            names.push("surface-readback");
        }

        let symptom = format!(
            "{} {:.1} s: handler elapsed time {:.0}% of interval, {}client-commit {} ingest for {} \
             ({:.2} ms/commit, {} commits)",
            place(episode),
            stats.seconds,
            100.0 * stats.busy_cpu,
            share.map_or(String::new(), |share| format!("{share:.0}% is ")),
            kind.to_uppercase(),
            who["label"].s(),
            mean / 1e6,
            row.count,
        );
        let numbers = copy_numbers(stats, row, buffer.as_ref(), share, refresh);
        found.push(
            Finding::new(
                "main-thread-copy",
                2,
                row.total as f64 / 1e6,
                symptom,
                numbers,
            )
            .culprit(who)
            .entries(spanmap::entries(&names))
            .episode(episode)
            .make(),
        );
    }

    found
}

fn full_damage(context: &Context, window: &Window, episode: Option<&Value>) -> Vec<Dict> {
    let stats = window.stats;
    let mut found = Vec::new();

    for (surface, buffer) in stats.buffers.iter() {
        let (count, total) = stats
            .commits
            .get(surface)
            .map_or((0, 0), |row| (row.count, row.total));
        let quiet = (buffer.samples as f64) < COMMIT_MIN_COUNT
            || (buffer.area_px as f64) < FULL_DAMAGE_MIN_PX
            || buffer.full_share < FULL_DAMAGE_SHARE;

        if quiet {
            continue;
        }

        let who = context.identify(*surface);
        let symptom = format!(
            "{}: {} damages {:.0}% of {} commits over its whole {:.1} Mpx buffer \
             ({:.0} MiB per full copy)",
            place(episode),
            who["label"].s(),
            100.0 * buffer.full_share,
            buffer.samples,
            buffer.area_px as f64 / 1e6,
            (buffer.area_px * 4) as f64 / f64::from(1 << 20),
        );
        let mut numbers = buffer.to_dict();
        numbers.insert("commits", count);
        found.push(
            Finding::new(
                "full-damage",
                2,
                total as f64 / 1e6,
                symptom,
                Value::Dict(numbers),
            )
            .culprit(who)
            .entries(spanmap::entries(&[
                "surface-buffer-geometry",
                "surface-full-upload",
            ]))
            .episode(episode)
            .make(),
        );
    }

    for (surface, row) in stats.uploads.iter() {
        if (row.count as f64) >= COMMIT_MIN_COUNT
            && row.full as f64 / row.count as f64 >= UPLOAD_FULL_SHARE
        {
            let who = context.identify(*surface);
            let symptom = format!(
                "{}: {} uploaded in full on {}/{} frames",
                place(episode),
                who["label"].s(),
                row.full,
                row.count
            );
            let numbers = obj! { "count" => row.count, "full" => row.full, "total" => row.total };
            found.push(
                Finding::new("full-upload", 2, row.total as f64 / 1e6, symptom, numbers)
                    .culprit(who)
                    .entries(spanmap::entries(&["surface-full-upload"]))
                    .episode(episode)
                    .make(),
            );
        }
    }

    found
}
