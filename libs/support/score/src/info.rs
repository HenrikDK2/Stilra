//! Keys that score nothing, listed so the coverage tests accept them.

/// Keys that score nothing on their own: counts behind a statistic, settings, labels, the
/// profiler's own cost, and the all-process gauge score, whose parts are scored above.
pub const INFO: &[(&str, &str)] = &[
    ("batch:score", "sum of parts scored per area"),
    ("profiler:resource_sampler.*", "profiler overhead"),
    ("profiler:trace_rings.*", "profiler overhead"),
    ("profiler:opt_switches.*", "switch hit counters"),
    ("profiler:cpu_sampler.status", "sampler setting"),
    ("profiler:cpu_sampler.hz", "sampler setting"),
    ("profiler:cpu_sampler.rows", "sampler coverage count"),
    ("profiler:cpu_sampler.stacks", "sampler coverage count"),
    ("profiler:cpu_sampler.kernel_included", "sampler setting"),
    (
        "profiler:cpu_sampler.kernel_samples",
        "sampler coverage count",
    ),
    ("profiler:cpu_sampler.running_ns", "sampler coverage"),
    ("profiler:vram.samples", "observation count"),
    ("profiler:vram.phases.name", "label"),
    ("profiler:vram.phases.samples", "observation count"),
    (
        "profiler:vram.sim.*",
        "simulated allocation accounting, unscored until confirmed on owner hardware",
    ),
    (
        "profiler:vram.sim.tags.*.*",
        "simulated allocation accounting per use",
    ),
    ("profiler:shm_routes.step", "label"),
    ("profiler:shm_routes.errno", "label"),
    ("profiler:shm_routes.width", "buffer shape"),
    ("profiler:shm_routes.height", "buffer shape"),
    ("profiler:shm_routes.bytes", "buffer shape"),
    ("profiler:shm_routes.format", "buffer shape"),
    ("profiler:shm_routes.driver", "label"),
    ("profiler:gauges.input_to_photon.*.n", "observation count"),
    ("profiler:gauges.input_to_photon.*.p50_ns", "p99 is scored"),
    ("profiler:gauges.input_to_photon.*.p999_ns", "p99 is scored"),
    ("profiler:gauges.input_trace.end", "simulated trace label"),
    (
        "profiler:gauges.input_trace.simulated",
        "simulated trace label",
    ),
    (
        "profiler:gauges.input_trace.*.end_to_end.*",
        "simulated trace; input_to_photon is scored",
    ),
    (
        "profiler:gauges.input_trace.*.stages.*.*",
        "simulated trace; input_to_photon is scored",
    ),
    ("profiler:gauges.frame_pacing.frames", "observation count"),
    ("profiler:gauges.frame_pacing.p50_ns", "p99 is scored"),
    (
        "profiler:gauges.simulated_display.frames",
        "observation count",
    ),
    (
        "profiler:gauges.simulated_display.host_late_frames",
        "host overran the GPU model",
    ),
    (
        "profiler:gauges.simulated_display.render_start_slack.*",
        "simulated schedule context",
    ),
    (
        "profiler:gauges.time_to_interactive.*.n",
        "observation count",
    ),
    (
        "profiler:gauges.time_to_interactive.*.p99_ns",
        "median is scored",
    ),
    (
        "profiler:gauges.time_to_interactive.*.p999_ns",
        "median is scored",
    ),
    (
        "profiler:gauges.session_transitions.*.n",
        "observation count",
    ),
    (
        "profiler:gauges.session_transitions.*.p99_ns",
        "median is scored",
    ),
    (
        "profiler:gauges.session_transitions.*.p999_ns",
        "median is scored",
    ),
    ("snapshot:libraries.path", "label"),
    ("snapshot:libraries.mappings", "mapping count"),
    ("snapshot:libraries.size_kib", "address space"),
    ("snapshot:client_peaks.client", "label"),
    ("snapshot:client_peaks.surfaces", "surface count"),
    ("report:gauges.client.available", "availability"),
    ("report:gauges.client.reason", "availability"),
    ("report:gauges.client.window_s", "window"),
    (
        "report:gauges.client.direct_scanout_observed",
        "observation count",
    ),
    (
        "report:gauges.client.copy_frames_observed",
        "observation count",
    ),
    ("report:gauges.client.clients.surface_id", "label"),
];
