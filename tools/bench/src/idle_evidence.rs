//! Window evidence of one profiled idle run: wakes by source, loop turns, frames, copies and
//! readbacks from the wm's dumped rings, within [start, end) seconds of CLOCK_MONOTONIC.

use crate::idle_profile::{
    Event, Profile, events, frames, percentile, regions, token_name, truthy,
};

use crate::common::Result;
use std::collections::BTreeMap;
use std::path::Path;

/// Frame-log facts inside the window: misses by cause, commit-to-flip ms and refresh periods.
#[derive(Default)]
struct FrameLog {
    misses: Vec<(String, u64)>,
    flip_ms: Vec<f64>,
    flip_periods: Vec<f64>,
}

fn frame_log(directory: &Path, from_ns: f64, until_ns: f64) -> FrameLog {
    let mut log = FrameLog::default();

    for frame in frames(directory) {
        let at = frame.get("frame_ns").as_f64().unwrap_or(0.0);
        let cause = frame.get("primary_cause").as_str().unwrap_or("");
        let late = truthy(frame.get("missed_vblank")) || truthy(frame.get("miss_reason"));
        let inside = at >= from_ns && at < until_ns;

        if late && !cause.is_empty() && cause != "idle" && inside {
            match log.misses.iter_mut().find(|(c, _)| c == cause) {
                Some(entry) => entry.1 += 1,
                None => log.misses.push((cause.to_owned(), 1)),
            }
        }

        let nonzero = |key: &str| frame.get(key).as_f64().filter(|v| *v != 0.0);
        let (received, shown) = (nonzero("last_commit_received_ns"), nonzero("composited_ns"));
        let spent = frame
            .get("commit_to_flip_ns")
            .as_f64()
            .or_else(|| received.zip(shown).map(|(r, s)| (s - r).max(0.0)));

        if let Some(spent) = spent.filter(|_| inside) {
            log.flip_ms.push(spent / 1e6);
            log.flip_periods
                .push(spent / nonzero("refresh_ns").unwrap_or(1.0));
        }
    }

    log
}

/// Event-handler spans per wake source, as rates, busiest first.
fn wake_sources(handlers: &[&Event], seconds: f64) -> Vec<(String, f64)> {
    let mut sources: Vec<(String, f64)> = Vec::new();

    for handler in handlers {
        let name = token_name(handler.arg0);

        match sources.iter_mut().find(|(n, _)| *n == name) {
            Some(entry) => entry.1 += 1.0 / seconds,
            None => sources.push((name, 1.0 / seconds)),
        }
    }

    sources.sort_by(|a, b| b.1.total_cmp(&a.1));

    sources
}

/// The thread that ran the most event handlers (the wm's main thread).
fn main_thread(handlers: &[&Event]) -> Option<i64> {
    let mut counts: BTreeMap<i64, usize> = BTreeMap::new();
    handlers
        .iter()
        .for_each(|e| *counts.entry(e.tid).or_default() += 1);

    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(tid, _)| tid)
}

fn ms(list: &[&Event]) -> Vec<f64> {
    list.iter().map(|e| e.dur / 1000.0).collect()
}

pub fn evidence(directory: &Path, start: f64, end: f64) -> Result<Profile> {
    let all = events(directory)?;
    let (start_us, end_us) = (start * 1e6, end * 1e6);
    let inside: Vec<&Event> = all
        .iter()
        .filter(|e| e.ts >= start_us && e.ts < end_us)
        .collect();
    let seconds = end - start;
    let named = |kind: &str, ph: &str| {
        inside
            .iter()
            .copied()
            .filter(|e| e.name == kind && e.ph == ph)
            .collect::<Vec<_>>()
    };

    let handlers = named("event-handler", "X");
    let sources = wake_sources(&handlers, seconds);
    let main = main_thread(&handlers);
    let copies = ms(&named("commit-copy", "X")
        .into_iter()
        .filter(|e| Some(e.tid) == main)
        .collect::<Vec<_>>());
    let commit_events = named("client-commit", "X");
    let commits = commit_events.len() as f64;
    let commit_ms = ms(&commit_events);
    let commit_cpu: Vec<f64> = named("commit-cpu", "i")
        .iter()
        .map(|e| e.arg1 / 1e6)
        .collect();
    let (apply, offthread) = (ms(&named("queued-apply", "X")), ms(&named("shm-copy", "X")));
    let presented = named("output-frame", "i").len() as f64;
    let fences = named("fence", "X").len() as f64;
    let scales = named("scale", "X");
    let cpu_frames = named("compose", "X")
        .iter()
        .filter(|f| scales.iter().any(|s| f.ts <= s.ts && s.ts < f.ts + f.dur))
        .count();
    let log = frame_log(directory, start_us * 1000.0, end_us * 1000.0);
    let per = |value: f64| value / seconds;
    let ratio = |value: f64| {
        if presented > 0.0 {
            value / presented
        } else {
            0.0
        }
    };

    let mut metrics: BTreeMap<String, f64> = BTreeMap::new();
    let mut put = |key: &str, value: f64| metrics.insert(key.to_owned(), value);
    put("turns_s", per(handlers.len() as f64));
    put("presented_s", per(presented));
    put("commits_s", per(commits));
    put("copies", copies.len() as f64);
    put(
        "copy_ms_per_commit",
        if commits > 0.0 {
            copies.iter().fold(0.0, |a, b| a + b) / commits
        } else {
            0.0
        },
    );
    put("copy_ms_max", copies.iter().copied().fold(0.0, f64::max));
    put("commit_ms_p50", percentile(&commit_ms, 50.0));
    put("commit_ms_p99", percentile(&commit_ms, 99.0));
    put("commit_cpu_ms_p50", percentile(&commit_cpu, 50.0));
    put("commit_cpu_ms_p99", percentile(&commit_cpu, 99.0));
    put("apply_ms_p99", percentile(&apply, 99.0));
    put("offthread_copies", offthread.len() as f64);
    put("offthread_copy_ms_p50", percentile(&offthread, 50.0));
    put("commit_flip_ms_p50", percentile(&log.flip_ms, 50.0));
    put("commit_flip_ms_p99", percentile(&log.flip_ms, 99.0));
    put(
        "commit_flip_periods_p50",
        percentile(&log.flip_periods, 50.0),
    );
    put(
        "commit_flip_periods_p99",
        percentile(&log.flip_periods, 99.0),
    );
    put("cpu_frames", cpu_frames as f64);
    put("gpu_frames", named("submit", "X").len() as f64);
    put("readbacks", named("surface-readback", "X").len() as f64);
    put("fence_spans", fences);
    put("fence_spans_per_frame", ratio(fences));
    put(
        "frame_fence_wakes_s",
        sources
            .iter()
            .find(|(n, _)| n == "gpu frame fence")
            .map_or(0.0, |s| s.1),
    );

    if presented > 0.0 {
        put("turns_per_frame", handlers.len() as f64 / presented);
    }

    metrics.extend(regions(directory)?);

    Ok(Profile {
        metrics,
        sources,
        misses: log.misses,
        report_error: None,
    })
}
