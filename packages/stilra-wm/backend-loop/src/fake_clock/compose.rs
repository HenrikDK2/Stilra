//! Frame composition for the fake KMS clock.

use super::Clock;
use std::io;
use stilra_trace::profile;
use wm_gpu_frame::frame_loop::GpuModState as _;
use wm_gpu_paint::fake_cursor::fake_cursor_attached;
use wm_ops_base::trace::TraceState as _;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

impl Clock {
    pub fn compose_frame(
        &self,
        state: &mut State,
        enabled: bool,
        cursor_only: bool,
    ) -> io::Result<()> {
        wm_gpu_paint::sdr_hardware::simulate(state, self.gamma_lut);
        let sequence = state.clock.seq.wrapping_add(1);
        state.capture.times.aims_for(self.timing.predicted());
        let compose = wm_backend_kms::frame_trace::begin(state, enabled, || self.profile_target());

        if cursor_only {
            state.clock.seq = sequence;
            profile::instant!("frame-cursor-only", [sequence, 0, 0, 0]);
            state.trace_frame(Some(state.drawn_output().id), sequence, true);
        } else {
            self.compose(state)?;
        }

        drop(compose);

        if profile::enabled() {
            let plane = fake_cursor_attached(state);
            wm_backend_kms::frame_trace::planes(sequence, !plane, plane);
        }

        Ok(())
    }

    /// Compose one frame on the Vulkan renderer.
    fn compose(&self, state: &mut State) -> io::Result<()> {
        // Test-only stall proves the journey still fails on compositor delays.
        if let Some(delay) = self.drag_stall
            && (state.drag.is_some()
                || self.profile_test == Some(super::profile_test::Delay::Compose))
        {
            std::thread::sleep(delay);
        }

        if state.dirty.is_empty() {
            state.dirty.add(state.drawn_area());
        }

        state.headless_compose(&state.sync.poll.clone())
    }
}
