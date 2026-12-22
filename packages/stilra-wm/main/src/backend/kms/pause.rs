//! Pausing for VT handoff and disarming before a same-owner HDR replacement.
use super::{Head, Phase, Seat, Session, plan::Result};
use crate::state::State;
use std::{io, os::fd::AsFd};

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
        restore_for_pause(cooperative, || self.head.restore_output());

        self.head.begin_pause(state);
        let card = self.head.plan.card.clone();
        self.head.clips.reset(&card);
        state.clear_scanout(&card);
        state.direct.planes = None;
        if let Err(error) = self.poll.unwatch(card.as_fd()) {
            stilra_log::warn!("kms", "pause: unwatch card failed: {error}");
        }
        self.seat.release_inputs(state);
        if let Err(error) = self.head.cancel_repaint() {
            stilra_log::warn!("kms", "pause: cancel repaint failed: {error}");
        }
        Ok(())
    }
}
