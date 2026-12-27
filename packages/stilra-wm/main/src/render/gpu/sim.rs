//! Per-frame simulated GPU work (lavapipe): exact counts of what the frame recorded, as
//! `gpu-sim*` instants for the profiler's `work_costs["gpu sim"]` rows.
use stilra_sys_vulkan::vk::sim_counters::{is_instrumented, take};

/// Drain the counters at the end of a frame's recording and emit them.
pub(super) fn record() {
    if !is_instrumented() || !stilra_trace::profile::enabled() {
        return;
    }

    let frame = take();

    stilra_trace::profile::instant!(
        "gpu-sim",
        [
            frame.passes,
            frame.draws,
            frame.pipeline_binds,
            frame.barriers
        ]
    );
    stilra_trace::profile::instant!(
        "gpu-sim-data",
        [
            frame.upload_bytes,
            frame.copy_bytes,
            frame.shm_import_bytes,
            frame.shaded_px
        ]
    );
    stilra_trace::profile::instant!(
        "gpu-sim-cost",
        [
            frame.transitions,
            frame.descriptor_updates,
            frame.render_cpu_ns,
            0
        ]
    );
}
