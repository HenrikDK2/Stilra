use wayland_server::protocol::wl_output::WlOutput;
use wm_render::{
    frame_callbacks::{FrameCallbacksState as _, FrameCallbacksSurface as _},
    presentation::{Frame, PresentationSurface as _},
};
use wm_state::{State, Surface};

pub fn submit(state: &mut State) {
    let overview = state.render.anim.overview.visible();
    let cursor = state.pointer.cursor.surface();
    let first = state.surfaces.iter_mut().position(|surface| {
        if surface.rect.is_some() && surface.frames.committed != 0 {
            return true;
        }

        let pointer = cursor == Some(&surface.obj);
        submit_surface(surface, &[], overview, pointer);
        false
    });
    let Some(first) = first else {
        return;
    };

    // Earlier iterations changed no coverage inputs. The remaining surfaces
    // share one snapshot, with no per-surface lazy-initialization branch.
    let hidden = state.occluded_ids();

    for surface in &mut state.surfaces[first..] {
        let pointer = cursor == Some(&surface.obj);
        submit_surface(surface, &hidden, overview, pointer);
    }

    state.callbacks.occlusion.recycle(hidden);
}

fn submit_surface(surface: &mut Surface, hidden: &[u32], overview: bool, pointer: bool) {
    surface.frames.submitted =
        if surface.frames.committed != 0 && surface.callback_visible(hidden, overview, pointer) {
            surface.frames.committed
        } else {
            0
        };

    if surface.rect.is_some() || pointer {
        // Vulkan composes every submitted frame.
        surface.submit_feedback(false);
    }
}

/// A fence can finish several frames between two refresh ticks.
pub fn complete(state: &mut State, refresh: Option<u32>, output_id: fn(&WlOutput) -> u32) -> bool {
    let mut frame = Frame::software(&mut state.clock.presentation_seq, refresh);
    let mut callbacks = false;

    for surface in &mut state.surfaces {
        if refresh.is_some() && surface.submitted_feedback() {
            let output = state
                .outputs
                .iter()
                .find(|output| Some(output.id) == surface.output);
            frame.set_period(output.unwrap_or(&state.outputs[0]).refresh_period_ns());
        }

        frame.complete_on(
            surface,
            &state.displays.wl,
            surface.output,
            &mut state.trace,
            output_id,
        );
        let count = std::mem::take(&mut surface.frames.submitted);
        surface.frames.completed = surface.frames.completed.max(count);
        // Eligibility belongs to the submitted frame, even after a later hide.
        callbacks |= surface.frames.completed != 0;
    }

    callbacks
}

/// A renderer handover ends its pending headless submission. Committed callback
/// requests stay queued for the replacement's normal pacing tick.
pub fn retire(state: &mut State, completed: bool, output_id: fn(&WlOutput) -> u32) {
    if completed {
        complete(state, None, output_id);
    }

    for surface in &mut state.surfaces {
        if !completed {
            surface.discard_submitted_feedback(&mut state.trace);
        }

        surface.frames.submitted = 0;
        surface.frames.completed = 0;
    }
}

pub fn send_completed(surface: &mut Surface, now: u32) {
    let count = std::mem::take(&mut surface.frames.completed);

    if count == 0 {
        return;
    }

    wm_ops_base::profile::surfaces::callback_sent(surface);
    surface.frames.submitted = surface.frames.submitted.saturating_sub(count);
    surface.frames.committed -= count;

    for callback in surface.frames.callbacks.drain(..count) {
        callback.done(now);
    }
}

fn callback_output(surface: &Surface, primary: u32, pointer: bool) -> u32 {
    if surface.rect.is_none() && pointer {
        primary
    } else {
        surface.output.unwrap_or(primary)
    }
}

/// Gpu callbacks behaviour of the compositor.
pub trait GpuCallbacksCrateState {
    fn pending_headless_outputs(&self) -> u32;
    fn headless_tick_output(&mut self, index: usize, output_id: fn(&WlOutput) -> u32);
}

impl GpuCallbacksCrateState for State {
    fn pending_headless_outputs(&self) -> u32 {
        use wm_state::output_bit;

        let busy = self.gpu_busy();
        let primary = self.outputs[0].id;
        let overview = self.render.anim.overview.visible();
        let hidden = (!busy).then(|| self.occluded_ids());
        let cursor = self.pointer.cursor.surface();
        let mut pending = 0;

        for surface in &self.surfaces {
            let pointer = cursor == Some(&surface.obj);
            let visible = surface.rect.is_some() || pointer;
            if surface.frames.completed != 0
                || !busy
                    && (surface.frames.committed != 0
                        && surface.callback_visible(
                            hidden
                                .as_deref()
                                .expect("occlusion is read before the walk"),
                            overview,
                            pointer,
                        )
                        || visible && (surface.ready_feedback() || surface.frames.timing.ready))
            {
                pending |= output_bit(callback_output(surface, primary, pointer));
            }
        }

        if let Some(hidden) = hidden {
            self.callbacks.occlusion.recycle(hidden);
        }

        if !busy
            && (self.sync.release.pending()
                || self.render.anim.active()
                || self.white_ease_active()
                || self.session.idle.veil.fading())
        {
            let fastest = self
                .outputs
                .iter()
                .max_by_key(|output| output.refresh_mhz)
                .expect("an output is pending");
            pending |= output_bit(fastest.id);
        }

        pending
    }

    #[inline]
    fn headless_tick_output(&mut self, index: usize, output_id: fn(&WlOutput) -> u32) {
        self.headless_tick_output_ready(index, self.gpu_busy(), output_id);
    }
}

/// Gpu callbacks behaviour of the compositor.
pub trait GpuCallbacksOwnState {
    fn headless_tick_output_ready(
        &mut self,
        index: usize,
        busy: bool,
        output_id: fn(&WlOutput) -> u32,
    );
    fn headless_tick_ready(&mut self, refresh: u32, busy: bool, output_id: fn(&WlOutput) -> u32);
}

impl GpuCallbacksOwnState for State {
    fn headless_tick_output_ready(
        &mut self,
        index: usize,
        busy: bool,
        output_id: fn(&WlOutput) -> u32,
    ) {
        let output = &self.outputs[index];
        let id = output.id;
        let _callbacks = stilra_trace::profile::span!("frame-callbacks", [u64::from(id), 0, 0, 0]);
        let primary = self.outputs[0].id;
        let frame =
            Frame::software_period(&mut self.clock.presentation_seq, output.refresh_period_ns());
        let now = (frame.ns / 1_000_000) as u32;
        let direct = self.present_path() == wm_trace_model::PresentPath::Direct;
        let overview = self.render.anim.overview.visible();
        let hidden = (!busy).then(|| self.occluded_ids());
        let cursor = self.pointer.cursor.surface();

        for surface in &mut self.surfaces {
            let pointer = cursor == Some(&surface.obj);

            if callback_output(surface, primary, pointer) != id {
                continue;
            }

            // A completed prefix was eligible when submitted, not when this tick runs.
            send_completed(surface, now);

            if busy {
                continue;
            }

            if surface.rect.is_some() || pointer {
                surface.submit_feedback(direct && surface.held.is_some());
                frame.complete_on(
                    surface,
                    &self.displays.wl,
                    surface.output,
                    &mut self.trace,
                    output_id,
                );
            }

            if surface.frames.committed != 0
                && surface.callback_visible(
                    hidden
                        .as_deref()
                        .expect("occlusion is read before the walk"),
                    overview,
                    pointer,
                )
            {
                wm_ops_base::profile::surfaces::callback_sent(surface);
                surface.frames.submitted = 0;
                let count = std::mem::take(&mut surface.frames.committed);

                for callback in surface.frames.callbacks.drain(..count) {
                    callback.done(now);
                }
            }
        }

        if let Some(hidden) = hidden {
            self.callbacks.occlusion.recycle(hidden);
        }
    }

    fn headless_tick_ready(&mut self, refresh: u32, busy: bool, output_id: fn(&WlOutput) -> u32) {
        // Newer work may be in flight. Deliver only requests covered by a
        // previous fence and move the in-flight watermark by the same count.
        let now = (stilra_sys::time::monotonic_ns() / 1_000_000) as u32;

        for surface in &mut self.surfaces {
            send_completed(surface, now);
        }

        if !busy {
            self.callbacks(Some(refresh), output_id);
        }
    }
}

/// Gpu callbacks behaviour of the compositor.
pub trait GpuCallbacksState {
    fn needs_headless_tick(&self) -> bool;
    fn headless_tick(&mut self, refresh: u32, output_id: fn(&WlOutput) -> u32);
}

impl GpuCallbacksState for State {
    fn needs_headless_tick(&self) -> bool {
        self.render
            .gpu
            .as_ref()
            .is_some_and(|gpu| gpu.core.completed_callbacks)
            || !self.gpu_busy() && self.pending_callbacks()
    }

    fn headless_tick(&mut self, refresh: u32, output_id: fn(&WlOutput) -> u32) {
        let Some(gpu) = &mut self.render.gpu else {
            self.callbacks(Some(refresh), output_id);
            return;
        };

        gpu.core.completed_callbacks = false;

        self.headless_tick_ready(refresh, self.gpu_busy(), output_id);
    }
}
