//! Per-frame simulated GPU work (lavapipe): exact counts of what the frame recorded, as
//! `gpu-sim*` instants for the profiler's `work_costs["gpu sim"]` rows.
use stilra_sys_vulkan_canvas::sim_counters::{Frame, take};

/// Drain the counters at the end of a frame's recording and emit them when profiling.
#[inline]
pub fn record(instrumented: bool) {
    record_with(instrumented, take);
}

fn record_with(instrumented: bool, take_frame: impl FnOnce() -> Frame) {
    if !instrumented {
        return;
    }

    let frame = take_frame();

    if !stilra_trace::profile::enabled() {
        return;
    }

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

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use stilra_sys_vulkan_canvas::{Area, Canvas, Device, QuadPipelines};
    use stilra_trace::profile::{self, Sample, Snapshot};

    fn start_profile() {
        profile::start();
        profile::instant!("sim-test-thread");
    }

    /// What this thread recorded under a `wanted` name: other tests draw while the profiler is on.
    fn own(recording: &Snapshot, wanted: impl Fn(&str) -> bool) -> Vec<&Sample> {
        let samples = recording.samples().iter();
        let marker = samples.clone().find(|s| s.name == "sim-test-thread");
        let thread = marker.expect("the thread marker").thread;
        samples
            .filter(|s| s.thread == thread && wanted(s.name))
            .collect()
    }

    fn draw_fills(canvas: &mut Canvas, count: usize) {
        let uploads = canvas.uploads().unwrap();
        let mut paint = uploads.paint().unwrap();
        for _ in 0..count {
            paint
                .fill(
                    Area {
                        x: 0,
                        y: 0,
                        width: 16,
                        height: 8,
                    },
                    [1., 0., 0., 1.],
                )
                .unwrap();
        }

        let fence = paint.submit().unwrap();
        canvas.completed().unwrap();
        drop(fence);
    }

    #[test]
    fn unprofiled_instrumented_frames_drain_before_mid_session_profiling() {
        let _profiler = stilra_test::profiler_lock();
        let pending = RefCell::new(Frame::default());
        let drain_calls = RefCell::new(0usize);
        let drain = || {
            *drain_calls.borrow_mut() += 1;
            std::mem::take(&mut *pending.borrow_mut())
        };

        // Pre-capture work on an instrumented canvas must be drained while profiling is off.
        assert!(!stilra_trace::profile::enabled());
        *pending.borrow_mut() = Frame {
            passes: 2,
            draws: 7,
            shaded_px: 4096,
            render_cpu_ns: 900,
            ..Frame::default()
        };
        record_with(true, drain);
        assert_eq!(*drain_calls.borrow(), 1);
        assert_eq!(*pending.borrow(), Frame::default());

        // Starting profiling mid-session must report only frame 1, never prior frames.
        start_profile();
        *pending.borrow_mut() = Frame {
            passes: 1,
            draws: 1,
            pipeline_binds: 1,
            barriers: 2,
            upload_bytes: 64,
            copy_bytes: 32,
            shm_import_bytes: 128,
            shaded_px: 16 * 8,
            transitions: 1,
            descriptor_updates: 3,
            render_cpu_ns: 42,
        };
        record_with(true, drain);
        let recording = stilra_trace::profile::stop();

        let sim = own(&recording, |name| name == "gpu-sim");
        let data = own(&recording, |name| name == "gpu-sim-data");
        let cost = own(&recording, |name| name == "gpu-sim-cost");

        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].args, [1, 1, 1, 2]);
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].args, [64, 32, 128, 16 * 8]);
        assert_eq!(cost.len(), 1);
        assert_eq!(cost[0].args, [1, 3, 42, 0]);
        assert_eq!(*drain_calls.borrow(), 2);

        // Non-instrumented hardware canvas returns immediately: zero drain calls, zero instants.
        start_profile();
        *pending.borrow_mut() = Frame {
            passes: 1,
            draws: 2,
            shaded_px: 2 * 16 * 8,
            ..Frame::default()
        };
        record_with(false, drain);
        let uninstrumented = stilra_trace::profile::stop();

        assert_eq!(*drain_calls.borrow(), 2);
        assert_eq!(pending.borrow().draws, 2);
        assert!(
            own(&uninstrumented, |name| name.starts_with("gpu-sim")).is_empty(),
            "uninstrumented canvas must not emit gpu-sim* instants"
        );
    }

    #[test]
    fn lavapipe_mid_session_profiling_excludes_prior_unprofiled_frames() {
        let _profiler = stilra_test::profiler_lock();
        let Ok(device) = Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };

        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut canvas = Canvas::new(graphics, 64, 64).unwrap();
        assert!(canvas.sim_counters_active());
        assert!(!stilra_trace::profile::enabled());

        // Warm up initial target transition and drain any prior process counters.
        draw_fills(&mut canvas, 1);
        record(canvas.sim_counters_active());

        // Unprofiled frame on lavapipe must still drain before profiling starts.
        draw_fills(&mut canvas, 3);
        record(canvas.sim_counters_active());

        start_profile();
        draw_fills(&mut canvas, 1);
        record(canvas.sim_counters_active());
        let recording = stilra_trace::profile::stop();

        let sim = own(&recording, |name| name == "gpu-sim");
        let data = own(&recording, |name| name == "gpu-sim-data");
        let cost = own(&recording, |name| name == "gpu-sim-cost");

        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].args[0], 1, "frame 1 should count only its own pass");
        assert_eq!(sim[0].args[1], 1, "frame 1 must not include prior draws");
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].args[3], 16 * 8);
        assert_eq!(cost.len(), 1);
        assert!(cost[0].args[2] > 0);
    }
}
