//! The area table: weight and feeding gauge keys per area. Add a new gauge here or the tests in
//! `wm-profile-report` and `stilra-bench` fail.

use crate::Area;

/// A gauge key of an area. `reference` is the value that counts as one cost point, so entries in
/// different units compare; it ranks work and is not a budget. `higher_is_better` flips the cost
/// to `(reference - value) / reference`.
pub struct Key {
    pub pattern: &'static str,
    pub reference: f64,
    pub higher_is_better: bool,
}

const fn lo(pattern: &'static str, reference: f64) -> Key {
    Key {
        pattern,
        reference,
        higher_is_better: false,
    }
}

const fn hi(pattern: &'static str, reference: f64) -> Key {
    Key {
        pattern,
        reference,
        higher_is_better: true,
    }
}

const MIB: f64 = 1_048_576.0;
const FRAME_NS: f64 = 16_700_000.0;
const FRAME_MS: f64 = 16.7;
/// One point is 100 MiB of PSS, as in the gauge score of `stilra-profile`.
const PSS_KIB: f64 = 102_400.0;
/// 0.1 MiB/min of RSS growth.
const GROWTH_KIB_MIN: f64 = 102.4;

const fn area(
    id: &'static str,
    label: &'static str,
    weight: u32,
    owner: bool,
    keys: &'static [Key],
) -> Area {
    Area {
        id,
        label,
        weight,
        owner,
        keys,
    }
}

/// Areas in the order `PERFORMANCE.md` lists them. Scale runs score on the base areas.
pub const AREAS: &[Area] = &[
    area(
        "latency",
        "latency",
        5,
        false,
        &[
            lo("batch:lag_p95_ms", FRAME_MS),
            lo("batch:lag_steady_ms", FRAME_MS),
            lo("batch:scale_lag_ms", FRAME_MS),
            lo("profiler:loop_block_ns", FRAME_NS),
        ],
    ),
    area(
        "gpu",
        "GPU",
        4,
        true,
        &[
            lo("profiler:scanout.grow_events", 1.0),
            lo("profiler:scanout.no_free_image_frames", 1.0),
            lo("profiler:shm_routes.count", 1.0),
        ],
    ),
    area(
        "vram",
        "VRAM",
        3,
        true,
        &[
            lo("batch:vram_peak_mib", 100.0),
            lo("batch:vram_end_mib", 100.0),
            lo("profiler:vram.peak_bytes", 100.0 * MIB),
            lo("profiler:vram.end_bytes", 100.0 * MIB),
            lo("profiler:vram.phases.peak_bytes", 100.0 * MIB),
            lo("profiler:vram.phases.end_bytes", 100.0 * MIB),
            lo("profiler:scanout.images", 4.0),
        ],
    ),
    area(
        "cpu",
        "CPU",
        2,
        false,
        &[
            lo("batch:cpu_s", 1.0),
            lo("batch:instructions_g", 1.0),
            lo("batch:cpu_ms_per_frame", 1.0),
            lo("batch:cpu_ms_per_commit", 1.0),
            lo("profiler:cpu_sampler.dropped_rows", 1.0),
            lo("profiler:cpu_sampler.lost_samples", 1.0),
            lo("profiler:cpu_sampler.uncovered_threads", 1.0),
            lo("report:gauges.all.processes.wm.cpu_percent", 1.0),
        ],
    ),
    area(
        "ram",
        "RAM",
        1,
        false,
        &[
            lo("batch:pss_mib", 100.0),
            lo("batch:pss_steady_mib", 100.0),
            lo("batch:rss_steady_mib", 100.0),
            lo("snapshot:libraries.pss_kib", PSS_KIB),
            lo("snapshot:libraries.rss_kib", PSS_KIB),
            lo("snapshot:heap.pss_kib", PSS_KIB),
            lo("snapshot:client_peaks.peak_bytes", 100.0 * MIB),
            lo("report:gauges.all.processes.wm.pss_kib", PSS_KIB),
        ],
    ),
    area(
        "input-to-photon",
        "input-to-photon",
        5,
        true,
        &[
            lo("batch:in_keyboard_p99_ms", FRAME_MS),
            lo("batch:in_mouse_p99_ms", FRAME_MS),
            lo("batch:in_other_p99_ms", FRAME_MS),
            lo("profiler:gauges.input_to_photon.*.p99_ns", FRAME_NS),
        ],
    ),
    area(
        "frame-pacing",
        "frame pacing",
        5,
        true,
        &[
            lo("batch:frame_p99_ms", FRAME_MS),
            lo("batch:frame_p999_ms", FRAME_MS),
            lo("batch:missed_vblanks_p1", 1.0),
            lo("batch:judder_p1", 1.0),
            lo("profiler:gauges.frame_pacing.p99_ns", FRAME_NS),
            lo("profiler:gauges.frame_pacing.p999_ns", FRAME_NS),
            lo("profiler:gauges.frame_pacing.missed_vblanks", 1.0),
            lo("profiler:gauges.frame_pacing.judder", 1.0),
            lo("batch:sim_frame_p99_ms", FRAME_MS),
            lo("batch:sim_frame_p999_ms", FRAME_MS),
            lo("batch:sim_missed_vblanks_p1", 1.0),
            lo("batch:sim_judder_p1", 1.0),
        ],
    ),
    area(
        "contention",
        "contention latency",
        5,
        false,
        &[
            lo("batch:loaded_lag_ms", FRAME_MS),
            lo("batch:load_slowdown_x", 2.0),
        ],
    ),
    area(
        "tti",
        "time to interactive",
        4,
        false,
        &[
            lo("batch:tti_launcher_ms", 100.0),
            lo("batch:tti_files_ms", 100.0),
            lo("batch:tti_portal_ms", 100.0),
            lo("batch:tti_notification_ms", 100.0),
            lo("batch:tti_workspace_ms", 100.0),
            lo("profiler:gauges.time_to_interactive.*.p50_ns", 100e6),
        ],
    ),
    area(
        "client-impact",
        "client impact",
        4,
        true,
        &[
            lo("report:gauges.client.composed_frames_per_s", 60.0),
            lo("report:gauges.client.extra_copies_per_frame", 1.0),
            hi("report:gauges.client.direct_scanout_hit_rate", 1.0),
            lo("report:gauges.client.clients.commits_per_s", 60.0),
        ],
    ),
    area(
        "transitions",
        "transitions",
        3,
        true,
        &[
            lo("batch:tr_greeter_ms", 250.0),
            lo("batch:tr_login_ms", 250.0),
            lo("batch:tr_resume_ms", 250.0),
            lo("batch:tr_vt_ms", 250.0),
            lo("batch:tr_hotplug_ms", 250.0),
            lo("batch:tr_mode_ms", 250.0),
            lo("profiler:gauges.session_transitions.*.p50_ns", 250e6),
        ],
    ),
    area(
        "idle",
        "idle cost",
        3,
        false,
        &[
            lo("batch:idle_wakeups_s", 50.0),
            lo("batch:idle_cpu_pct", 1.0),
            lo("report:gauges.idle.processes.wm.wakeups_per_s", 50.0),
            lo("report:gauges.idle.processes.wm.cpu_percent", 1.0),
        ],
    ),
    area(
        "memory-growth",
        "memory growth",
        2,
        false,
        &[
            lo("batch:rss_slope_kib_min", GROWTH_KIB_MIN),
            lo(
                "report:gauges.all.processes.wm.rss_slope_kib_per_min",
                GROWTH_KIB_MIN,
            ),
            lo("report:gauges.all.processes.wm.minor_faults_per_s", 1000.0),
            lo("report:gauges.all.processes.wm.major_faults_per_s", 1.0),
            lo("report:gauges.cache.growth_bytes_per_hour", 10.0 * MIB),
        ],
    ),
    area(
        "other-cpu",
        "other-process CPU",
        2,
        false,
        &[
            lo("report:gauges.all.processes.other.cpu_percent", 1.0),
            lo("report:gauges.idle.processes.other.cpu_percent", 1.0),
            lo("report:gauges.idle.processes.other.wakeups_per_s", 50.0),
        ],
    ),
    area(
        "other-ram",
        "other-process RAM",
        1,
        false,
        &[
            lo("report:gauges.all.processes.other.pss_kib", PSS_KIB),
            lo(
                "report:gauges.all.processes.other.rss_slope_kib_per_min",
                GROWTH_KIB_MIN,
            ),
            lo(
                "report:gauges.all.processes.other.minor_faults_per_s",
                1000.0,
            ),
            lo("report:gauges.all.processes.other.major_faults_per_s", 1.0),
        ],
    ),
    area(
        "disk",
        "disk I/O",
        1,
        false,
        &[
            lo("batch:write_mib_hour", 10.0),
            lo(
                "report:gauges.all.processes.*.write_bytes_per_hour",
                10.0 * MIB,
            ),
            lo("report:gauges.all.processes.*.write_syscalls_per_s", 10.0),
            lo("report:gauges.all.processes.*.fsync_count", 1.0),
        ],
    ),
];
