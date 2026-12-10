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
    let mut frame = Frame::software(&mut state.presentation_seq, refresh);
    let mut callbacks = false;

    for surface in &mut state.surfaces {
        if refresh.is_some() && surface.submitted_feedback() {
            let output = state
                .outputs
                .iter()
                .find(|output| Some(output.id) == surface.output);
            frame.set_period(output.unwrap_or(&state.outputs[0]).refresh_period_ns());
        }

        frame.complete_on(surface, &state.wl_outputs, surface.output, &mut state.trace);
        let count = std::mem::take(&mut surface.submitted_callbacks);
        surface.completed_callbacks = surface.completed_callbacks.max(count);
        callbacks |= surface.rect.is_some() && surface.completed_callbacks != 0;
    }

    callbacks
}

impl State {
    pub(crate) fn pending_headless_outputs(&self) -> u32 {
        use crate::state::output_bit;

        let busy = self.gpu_busy();
        let primary = self.outputs[0].id;
        let mut pending = 0;

        for surface in self
            .surfaces
            .iter()
            .filter(|surface| surface.rect.is_some())
        {
            if surface.completed_callbacks != 0
                || !busy
                    && (surface.committed_callbacks != 0
                        || surface.ready_feedback()
                        || surface.timing.ready)
            {
                pending |= output_bit(surface.output.unwrap_or(primary));
            }
        }

        if !busy
            && (self.dma_release.pending()
                || self.render.anim.active()
                || self.render.night.fading()
                || self.white_ease_active()
                || self.idle.veil.fading())
        {
            let fastest = self
                .outputs
                .iter()
                .max_by_key(|output| output.refresh_mhz)
                .unwrap();
            pending |= output_bit(fastest.id);
        }

        pending
    }

    pub(crate) fn headless_tick_output(&mut self, index: usize) {
        let output = &self.outputs[index];
        let id = output.id;
        let _callbacks = stilra_trace::profile::span!("frame-callbacks", [u64::from(id), 0, 0, 0]);
        let primary = self.outputs[0].id;
        let frame = Frame::software_period(&mut self.presentation_seq, output.refresh_period_ns());
        let now = (frame.ns / 1_000_000) as u32;
        let busy = self.gpu_busy();
        let direct = self.present_path() == crate::render::direct::PresentPath::Direct;

        for surface in &mut self.surfaces {
            if surface.rect.is_none() || surface.output.unwrap_or(primary) != id {
                continue;
            }

            let completed = std::mem::take(&mut surface.completed_callbacks);

            let count = if busy {
                surface.submitted_callbacks = surface.submitted_callbacks.saturating_sub(completed);
                surface.committed_callbacks -= completed;
                completed
            } else {
                surface.submit_feedback(direct && surface.held.is_some());
                frame.complete_on(surface, &self.wl_outputs, surface.output, &mut self.trace);
                std::mem::take(&mut surface.committed_callbacks)
            };

            for callback in surface.callbacks.drain(..count) {
                callback.done(now);
            }
        }
    }

    pub fn needs_headless_tick(&self) -> bool {
        self.render
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.core.completed_callbacks)
            || !self.gpu_busy() && self.pending_callbacks()
    }

    pub fn headless_tick(&mut self, refresh: u32) {
        let Some(gpu) = &mut self.render.gpu else {
            self.callbacks(Some(refresh));
            return;
        };

        gpu.core.completed_callbacks = false;

        if gpu.core.pending.is_none() {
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
