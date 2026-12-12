use crate::{
    handlers::{cursor_shape::Cursor, presentation::Frame},
    state::State,
};
use wayland_server::protocol::wl_surface::WlSurface;

fn cursor_surface(cursor: &Cursor) -> Option<&WlSurface> {
    cursor.source.as_ref()?.surface.as_ref()
}

pub(super) fn submit(state: &mut State) {
    let cursor = cursor_surface(&state.cursor);

    for surface in &mut state.surfaces {
        if surface.rect.is_some() || cursor == Some(&surface.obj) {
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
    let cursor = cursor_surface(&state.cursor);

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
        callbacks |= (surface.rect.is_some() || cursor == Some(&surface.obj))
            && surface.completed_callbacks != 0;
    }

    callbacks
}

impl State {
    pub(crate) fn pending_headless_outputs(&self) -> u32 {
        use crate::state::output_bit;

        let busy = self.gpu_busy();
        let primary = self.outputs[0].id;
        let cursor = cursor_surface(&self.cursor);
        let mut pending = 0;

        for surface in self
            .surfaces
            .iter()
            .filter(|surface| surface.rect.is_some() || cursor == Some(&surface.obj))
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
        let cursor = cursor_surface(&self.cursor);

        for surface in &mut self.surfaces {
            let active = if surface.rect.is_some() {
                surface.output.unwrap_or(primary) == id
            } else {
                cursor == Some(&surface.obj) && id == primary
            };

            if !active {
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
        let cursor = cursor_surface(&self.cursor);

        for surface in &mut self.surfaces {
            let count = std::mem::take(&mut surface.completed_callbacks);

            if surface.rect.is_some() || cursor == Some(&surface.obj) {
                surface.submitted_callbacks = surface.submitted_callbacks.saturating_sub(count);
                surface.committed_callbacks -= count;

                for callback in surface.callbacks.drain(..count) {
                    callback.done(now);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_surface_callbacks_complete_in_gpu_callbacks() {
        let (mut display, mut state, mut client) = crate::backend::kms::cursor_state();

        assert_ne!(state.pending_headless_outputs(), 0);
        submit(&mut state);
        assert_eq!(state.surfaces[0].submitted_callbacks, 1);
        assert_eq!(state.surfaces[1].submitted_callbacks, 0);
        assert!(complete(&mut state, Some(60)));
        assert_eq!(state.surfaces[0].completed_callbacks, 1);
        client.assert_done(&mut display, &[]);
        state.headless_tick_output(0);
        assert_eq!(state.surfaces[0].committed_callbacks, 0);
        assert!(state.surfaces[0].callbacks.is_empty());
        assert_eq!(state.surfaces[1].committed_callbacks, 1);
        client.assert_done(&mut display, &[0]);
    }

    #[test]
    fn cursor_surface_callbacks_complete_without_gpu() {
        let (mut display, mut state, mut client) = crate::backend::kms::cursor_state();

        assert!(state.pending_callbacks());
        state.headless_tick(60);
        assert_eq!(state.surfaces[0].committed_callbacks, 0);
        assert_eq!(state.surfaces[1].committed_callbacks, 1);
        client.assert_done(&mut display, &[0]);
    }
}
