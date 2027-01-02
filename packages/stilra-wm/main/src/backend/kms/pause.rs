//! Pausing for VT handoff and disarming before a same-owner HDR replacement.
use super::{head::Head, seat::Seat, session::Session};
use crate::backend::kms::scanout::retirement::clear_scanout;
use crate::commit::dmabuf::release::DmabufReleaseStateOps as _;
use crate::input::keys::KeyEntryState;
use crate::render::frame_callbacks::overdue::FrameCallbacksOverdueState as _;
use crate::render::views::ViewsState as _;
use crate::state::State;
use std::io;
use std::os::fd::AsFd;
use wm_kms::plan::Result;
use wm_kms_api::phase::Phase;

#[cfg(feature = "unit-tests")]
mod tests;

/// Disarm first: metadata and owners remain unchanged if the timer rejects it.
pub(super) fn disarm(
    deadline: Option<u64>,
    timer: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if deadline.is_some() {
        timer()?;
    }
    Ok(())
}

/// Best-effort output restore during VT pause: a failure must never abort the
/// pause before logind receives `PauseDeviceComplete`.
pub(super) fn restore_for_pause(cooperative: bool, restore: impl FnOnce() -> io::Result<()>) {
    if cooperative && let Err(error) = restore() {
        stilra_log::warn!("kms", "pause: restore output failed: {error}");
    }
}

impl Head<'_> {
    fn begin_pause(&mut self, state: &mut State) {
        self.phase = Phase::Paused;
        self.retry_flip.cancel();
        if self.pending.take().is_some() {
            state.finish_dma_release();
        }

        self.vblank.cancel(state);
        state.display_left();
    }

    /// Lets go of the planes and framebuffers. Another session draws now.
    fn leave_planes(&mut self, state: &mut State, cooperative: bool) {
        restore_for_pause(cooperative, || self.restore_output());
        self.begin_pause(state);
        let card = self.plan.card.clone();
        self.clips.reset(&card);
        clear_scanout(state, &card);
        state.direct.planes = None;
    }

    /// HDR replaces only display resources; the card/input watches stay registered.
    pub(super) fn disarm_for_replacement(&self) -> Result<()> {
        disarm(self.pace.deadline, || self.pace.timer.set_at(0))?;
        Ok(())
    }
}

impl Seat<'_> {
    fn release_inputs(&mut self, state: &mut State) {
        for slot in 0..self.inputs.len() {
            if self.inputs[slot].is_some() {
                self.remove_input(slot, state);
            }
        }

        state.reset_input();
        state
            .trace
            .push(crate::trace::Event::Number("kms-pause", state.clock.seq));
    }
}

impl Session<'_> {
    pub fn pause(&mut self, state: &mut State, cooperative: bool) -> Result<()> {
        for mut head in self.others.drain(..).rev() {
            state.in_view(head.output, |state| head.leave_planes(state, cooperative));
            state.drop_view(head.output);
        }

        self.head.leave_planes(state, cooperative);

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
