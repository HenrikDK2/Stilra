//! bench-idle evidence lines and the gates' derived metrics (pixels, syscalls, fence).

use crate::idle_profile::Profile;
use crate::idle_report::mean;
use crate::idle_run::Run;

/// Where the kernel drops anon VMA names, take `stilra:pixels` PSS from the profiled run's region
/// table (one sample; the profiler does not allocate pixels). Returns the source.
pub fn fill_pixels(plain: &mut [Run], profiled: &Run) -> &'static str {
    if plain.iter().all(|run| run.metrics.contains_key("pixels")) {
        return "smaps label";
    }

    let profile = profiled.profile.clone().unwrap_or_default();

    for run in plain {
        run.metrics.insert("pixels".into(), profile.get("pixels"));
        run.metrics
            .insert("vk-host-import".into(), profile.get("vk_host_import"));
    }

    "profiler region table"
}

/// Syscalls per turn come from the separate strace pass (strace slows the wm, so it never shares
/// a window with the gated CPU and wakes); strace inflates the turn counter, so convert via the
/// untraced ctxt switches/cycle.
pub fn fill_syscalls(plain: &mut [Run], traced: &Run) {
    let per_cycle = traced.get("syscalls_per_cycle").unwrap_or(0.0);

    for run in plain {
        run.metrics.insert("syscalls_per_cycle".into(), per_cycle);

        if let Some(turns) = run.get("ctxt_per_cycle") {
            run.metrics
                .insert("syscalls_per_ctxt".into(), per_cycle / turns);
        }
    }
}

/// E2 gate values come from the profiled window's trace (never from /proc).
pub fn fill_fence(plain: &mut [Run], profiled: &Run) {
    let profile = profiled.profile.clone().unwrap_or_default();

    for run in plain {
        run.metrics
            .insert("fence_wakes_s".into(), profile.get("frame_fence_wakes_s"));
        run.metrics.insert(
            "fence_spans_per_frame".into(),
            profile.get("fence_spans_per_frame"),
        );
    }
}

pub fn describe_fence(label: &str, profiled: &Run) -> Vec<String> {
    let Some(profile) = &profiled.profile else {
        return Vec::new();
    };

    let scanout = if profile.get("gpu_frames") > 0.0 {
        "GPU frames: the gate is live"
    } else {
        "no GPU frames on this path (lavapipe has no scanout targets): the gate is vacuous"
    };

    vec![format!(
        "  {label} E2: {} main-thread fence spans ({:.2}/frame), \
            'gpu frame fence' wakes {:.1}/s, GPU frames {}; {scanout}",
        profile.get("fence_spans"),
        profile.get("fence_spans_per_frame"),
        profile.get("frame_fence_wakes_s"),
        profile.get("gpu_frames")
    )]
}

pub fn describe_syscalls(label: &str, plain: &[Run], traced: &Run) -> Vec<String> {
    let top: Vec<String> = traced
        .top
        .iter()
        .map(|(name, rate)| format!("{name} {rate:.2}"))
        .collect();

    vec![format!(
        "  {label} syscalls (strace -c -f over {:.0} cycles/s): \
            {:.2}/cycle = {:.2}/ctxt switch at {:.2} ctxt switches/cycle; per cycle: {}",
        traced.get("cycles_s").unwrap_or(0.0),
        traced.get("syscalls_per_cycle").unwrap_or(0.0),
        mean(plain, "syscalls_per_ctxt"),
        mean(plain, "ctxt_per_cycle"),
        top.join(", ")
    )]
}

/// Evidence lines: E1/E3 means of the plain runs, then the profiled run's details.
pub fn describe(label: &str, plain: &[Run], profiled: &Run) -> Vec<String> {
    let mut lines = Vec::new();

    if mean(plain, "commits") != 0.0 {
        lines.push(format!(
            "  {label} E1: {:.1} commits/s, {:.0} faults/commit",
            mean(plain, "commits") / mean(plain, "seconds"),
            mean(plain, "faults_per_commit")
        ));
    }

    if mean(plain, "cycles_s") != 0.0 {
        lines.push(format!(
            "  {label} E3: {:.1} cycles/s, {:.2} ctxt switches/cycle, {:.0} us CPU/cycle, CPU {:.2} %",
            mean(plain, "cycles_s"),
            mean(plain, "ctxt_per_cycle"),
            mean(plain, "cpu_per_cycle_us"),
            mean(plain, "cpu")
        ));
    }

    if let Some(p) = &profiled.profile {
        lines.extend(describe_profile(label, p));
    }

    let classes = ["memfd/shm", "heap/anon", "driver-libs", "files"];
    let parts: Vec<String> = classes
        .iter()
        .map(|k| format!("{k} {:.1}", mean(plain, k)))
        .collect();
    lines.push(format!("  {label} PSS MiB: {}", parts.join(", ")));

    lines
}

fn describe_profile(label: &str, profile: &Profile) -> Vec<String> {
    let sources: Vec<String> = profile
        .sources
        .iter()
        .map(|(name, rate)| format!("{name} {rate:.1}"))
        .collect();
    let misses: Vec<String> = profile
        .misses
        .iter()
        .map(|(cause, n)| format!("{cause} {n}"))
        .collect();
    let misses = if misses.is_empty() {
        "none".to_owned()
    } else {
        misses.join(", ")
    };
    let g = |key: &str| profile.get(key);
    let mut lines = vec![
        format!("  {label} wakes/s by source: {}", sources.join(", ")),
        format!(
            "  {label} profiled: turns/frame {:.2}, presented/s {:.1}, \
            commits/s {:.1}, copies {} at {:.2} ms/commit (max {:.2}), \
            CPU-scale frames {}, GPU frames {}, readbacks {}",
            g("turns_per_frame"),
            g("presented_s"),
            g("commits_s"),
            g("copies"),
            g("copy_ms_per_commit"),
            g("copy_ms_max"),
            g("cpu_frames"),
            g("gpu_frames"),
            g("readbacks")
        ),
        format!(
            "  {label} main-thread commit: wall p50 {:.3} ms, p99 {:.3} ms, \
            CPU p50 {:.3} ms, p99 {:.3} ms, queued apply p99 {:.3} ms; \
            off-thread copies {} at p50 {:.2} ms; frame misses: {misses}",
            g("commit_ms_p50"),
            g("commit_ms_p99"),
            g("commit_cpu_ms_p50"),
            g("commit_cpu_ms_p99"),
            g("apply_ms_p99"),
            g("offthread_copies"),
            g("offthread_copy_ms_p50")
        ),
        format!(
            "  {label} commit to frame: p50 {:.2} ms ({:.2} refreshes), p99 {:.2} ms ({:.2})",
            g("commit_flip_ms_p50"),
            g("commit_flip_periods_p50"),
            g("commit_flip_ms_p99"),
            g("commit_flip_periods_p99")
        ),
        format!(
            "  {label} E9 pixels: PSS {:.1} MiB (surface copies {:.1}, \
            software canvas {:.1}), vk-host-import {:.1}",
            g("pixels"),
            g("pixel_copies"),
            g("software_canvas"),
            g("vk_host_import")
        ),
    ];

    if let Some(error) = &profile.report_error {
        lines.push(format!("  {label} profile report.md failed: {error}"));
    }

    lines
}
