//! Pausing for VT handoff and disarming before a same-owner HDR replacement.
use crate::SeatHost;
use crate::{seat::Seat, session::Session};
use wm_backend_kms::head::Head;
use wm_backend_kms::scanout::retirement::clear_scanout;
use wm_commit_dmabuf::release::DmabufReleaseStateOps as _;

use std::io;
use std::os::fd::AsFd;
#[cfg(test)]
pub use wm_backend_display::disarm;
use wm_kms_api::phase::Phase;
use wm_kms_plan::plan::Result;
use wm_render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use wm_render::views::ViewsState as _;
use wm_state::State;

#[cfg(test)]
mod tests;

/// Best-effort output restore during VT pause: a failure must never abort the
/// pause before logind receives `PauseDeviceComplete`.
pub fn restore_for_pause(cooperative: bool, restore: impl FnOnce() -> io::Result<()>) {
    if cooperative && let Err(error) = restore() {
        stilra_log::warn!("kms", "pause: restore output failed: {error}");
    }
}

fn begin_pause(head: &mut Head<'_>, state: &mut State) {
    head.phase = Phase::Paused;
    head.retry_flip.cancel();
    if head.pending.take().is_some() {
        state.finish_dma_release();
    }

    head.vblank.cancel(state);
    state.display_left();
}

/// Lets go of the planes and framebuffers. Another session draws now.
fn leave_planes(head: &mut Head<'_>, state: &mut State, cooperative: bool) {
    restore_for_pause(cooperative, || head.restore_output());
    begin_pause(head, state);
    let card = head.plan.card.clone();
    head.clips.reset(&card);
    clear_scanout(state, &card);
    state.direct.planes = None;
}

impl<H: SeatHost> Seat<'_, H> {
    fn release_inputs(&mut self, state: &mut State) {
        for slot in 0..self.inputs.len() {
            if self.inputs[slot].is_some() {
                self.remove_input(slot, state);
            }
        }

        H::reset_input(state);
        state
            .trace
            .push(wm_trace_model::Event::Number("kms-pause", state.clock.seq));
    }
}

impl<H: SeatHost> Session<'_, H> {
    pub fn pause(&mut self, state: &mut State, cooperative: bool) -> Result<()> {
        for mut head in self.others.drain(..).rev() {
            state.in_view(head.output, |state| {
                leave_planes(&mut head, state, cooperative)
            });
            state.drop_view(head.output);
        }

        leave_planes(&mut self.head, state, cooperative);

        if let Err(error) = self.poll.unwatch(self.head.plan.card.as_fd()) {
            stilra_log::warn!("kms", "pause: unwatch card failed: {error}");
        }
        self.seat.release_inputs(state);
        if let Err(error) = self.head.cancel_repaint() {
            stilra_log::warn!("kms", "pause: cancel repaint failed: {error}");
        }
        Ok(())
    }
}
