//! Per-frame simulated GPU work (lavapipe): exact counts of what the frame recorded, as
//! `gpu-sim*` instants for the profiler's `work_costs["gpu sim"]` rows.
use stilra_sys_vulkan::vk::sim_counters::{Frame, take};

/// Drain the counters at the end of a frame's recording and emit them when profiling.
pub(super) fn record(instrumented: bool) {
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

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Mutex;
    use stilra_sys_vulkan::vk::{Area, Canvas, Device, QuadPipelines};

    static PROFILE_LOCK: Mutex<()> = Mutex::new(());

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

    #[stilra_unit::test]
    fn unprofiled_instrumented_frames_drain_before_mid_session_profiling() {
        let _lock = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
        stilra_trace::profile::start();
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

        let sim: Vec<_> = recording
            .samples()
            .iter()
            .filter(|sample| sample.name == "gpu-sim")
            .collect();
        let data: Vec<_> = recording
            .samples()
            .iter()
            .filter(|sample| sample.name == "gpu-sim-data")
            .collect();
        let cost: Vec<_> = recording
            .samples()
            .iter()
            .filter(|sample| sample.name == "gpu-sim-cost")
            .collect();

        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].args, [1, 1, 1, 2]);
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].args, [64, 32, 128, 16 * 8]);
        assert_eq!(cost.len(), 1);
        assert_eq!(cost[0].args, [1, 3, 42, 0]);
        assert_eq!(*drain_calls.borrow(), 2);

        // Non-instrumented hardware canvas returns immediately: zero drain calls, zero instants.
        stilra_trace::profile::start();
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
            uninstrumented
                .samples()
                .iter()
                .all(|sample| !sample.name.starts_with("gpu-sim")),
            "uninstrumented canvas must not emit gpu-sim* instants"
        );
    }

    #[stilra_unit::test]
    fn lavapipe_mid_session_profiling_excludes_prior_unprofiled_frames() {
        let _lock = PROFILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

        stilra_trace::profile::start();
        draw_fills(&mut canvas, 1);
        record(canvas.sim_counters_active());
        let recording = stilra_trace::profile::stop();

        let sim: Vec<_> = recording
            .samples()
            .iter()
            .filter(|sample| sample.name == "gpu-sim")
            .collect();
        let data: Vec<_> = recording
            .samples()
            .iter()
            .filter(|sample| sample.name == "gpu-sim-data")
            .collect();
        let cost: Vec<_> = recording
            .samples()
            .iter()
            .filter(|sample| sample.name == "gpu-sim-cost")
            .collect();

        assert_eq!(sim.len(), 1);
        assert_eq!(sim[0].args[0], 1, "frame 1 should count only its own pass");
        assert_eq!(sim[0].args[1], 1, "frame 1 must not include prior draws");
        assert_eq!(data.len(), 1);
        assert_eq!(data[0].args[3], 16 * 8);
        assert_eq!(cost.len(), 1);
        assert!(cost[0].args[2] > 0);
    }
}
