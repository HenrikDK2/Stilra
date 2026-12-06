//! Frame composition for the fake KMS clock.

use super::Clock;
use crate::{state::State, trace::Event};
use std::io;

impl Clock {
    /// Compose one frame on the GPU renderer or the software scanout path.
    pub(super) fn compose(&self, state: &mut State) -> io::Result<()> {
        if state.gpu.is_some() {
            // Test-only stall proves the journey still fails on compositor delays.
            if let Some(delay) = self.drag_stall
                && state.drag.is_some()
            {
                std::thread::sleep(delay);
            }

            if state.dirty.is_empty() {
                state.dirty.add(state.bounds());
            }

            state.headless_compose(&state.dma_poll.clone(), self.measure)?;
        } else {
            state.prepare_present();
            state.scan_out_fake();
            state.compose();
            state.seq += 1;
            state.trace.push(Event::Number("frame", state.seq));
        }

        Ok(())
    }
}
