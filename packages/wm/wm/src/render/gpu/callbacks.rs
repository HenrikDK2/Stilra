use crate::{handlers::presentation::Frame, state::State};

pub(super) fn submit(state: &mut State) {
    for surface in &mut state.surfaces {
        if surface.rect.is_some() {
            surface.submitted_callbacks = surface.committed_callbacks;
            // Vulkan composes every submitted frame.
            surface.submit_feedback(false);
        }
    }
}

/// A fence can finish several frames between two refresh ticks.
pub(super) fn complete(state: &mut State, refresh: Option<u32>) -> bool {
    let frame = Frame::software(&mut state.presentation_seq, refresh);
    let mut callbacks = false;

    for surface in &mut state.surfaces {
        frame.complete_on(surface, &state.wl_outputs, surface.output, &mut state.trace);
        let count = std::mem::take(&mut surface.submitted_callbacks);
        surface.completed_callbacks = surface.completed_callbacks.max(count);
        callbacks |= surface.rect.is_some() && surface.completed_callbacks != 0;
    }

    callbacks
}

impl State {
    pub fn needs_headless_tick(&self) -> bool {
        self.gpu.as_ref().is_some_and(|gpu| gpu.completed_callbacks)
            || !self.gpu_busy() && self.pending_callbacks()
    }

    pub fn headless_tick(&mut self, refresh: u32) {
        let Some(gpu) = &mut self.gpu else {
            self.callbacks(Some(refresh));
            return;
        };

        gpu.completed_callbacks = false;

        if gpu.pending.is_none() {
            for surface in &mut self.surfaces {
                surface.completed_callbacks = 0;
            }

            self.callbacks(Some(refresh));
            return;
        }

        // Newer work may be in flight. Deliver only requests covered by a
        // previous fence and move the in-flight watermark by the same count.
        let now = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        for surface in &mut self.surfaces {
            let count = std::mem::take(&mut surface.completed_callbacks);

            if surface.rect.is_some() {
                surface.submitted_callbacks = surface.submitted_callbacks.saturating_sub(count);
                surface.committed_callbacks -= count;

                for callback in surface.callbacks.drain(..count) {
                    callback.done(now);
                }
            }
        }
    }
}
