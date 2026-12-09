//! Frame composition for the fake KMS clock.

use super::Clock;
use crate::{state::State, trace::Event};
use std::io;
use stilra_sys::time::monotonic_ns;
use stilra_trace::profile;

impl Clock {
    pub(super) fn compose_frame(
        &self,
        state: &mut State,
        enabled: bool,
        cursor_only: bool,
    ) -> io::Result<()> {
        let sequence = state.seq.wrapping_add(1);
        let start = (self.measure && !cursor_only).then(monotonic_ns);
        let compose = super::super::frame_trace::begin(state, enabled, || self.profile_target());

        if cursor_only {
            state.seq = sequence;
            profile::instant!("frame-cursor-only", [sequence, 0, 0, 0]);
            state.trace_frame(Some(state.outputs[0].id), sequence, true);
        } else {
            self.compose(state)?;
        }

        drop(compose);

        if profile::enabled() {
            let plane = state.fake_cursor_attached();
            super::super::frame_trace::planes(sequence, !plane, plane);
        }

        if let Some(start) = start {
            state.trace.push(Event::Number(
                "fake-compose-ns",
                monotonic_ns().saturating_sub(start),
            ));
        }

        Ok(())
    }

    /// Compose one frame on the GPU renderer or the software scanout path.
    fn compose(&self, state: &mut State) -> io::Result<()> {
        // Test-only stall proves the journey still fails on compositor delays.
        if let Some(delay) = self.drag_stall
            && (state.drag.is_some()
                || self.profile_test == Some(super::profile_test::Delay::Compose))
        {
            std::thread::sleep(delay);
        }

        if state.gpu.is_some() {
            if state.dirty.is_empty() {
                state.dirty.add(state.bounds());
            }

            state.headless_compose(&state.dma_poll.clone(), self.measure)?;
        } else {
            state.prepare_present();
            state.scan_out_fake();
            state.compose();
            state.seq += 1;
            state.trace_frame(Some(state.outputs[0].id), state.seq, true);
        }

        Ok(())
    }
}
