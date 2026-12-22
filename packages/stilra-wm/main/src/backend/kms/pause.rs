//! Pausing for VT handoff and disarming before a same-owner HDR replacement.
use super::{Phase, Session, plan::Result};
use crate::state::State;
use std::{io, os::fd::AsFd};

#[cfg(feature = "unit-tests")]
#[path = "pause_tests.rs"]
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

impl Session<'_> {
    fn begin_pause(&mut self, state: &mut State) {
        self.phase = Phase::Paused;
        self.retry_flip.cancel();
        if self.pending.take().is_some() {
            state.finish_dma_release();
        }

        self.vblank.cancel(state);
        state.display_left();
    }

    fn release_inputs(&mut self, state: &mut State) {
        for slot in 0..self.inputs.len() {
            if self.inputs[slot].is_some() {
                self.remove_input(slot, state);
            }
        }

        state.reset_input();
        state
            .trace
            .push(crate::trace::Event::Number("kms-pause", state.seq));
    }

    pub fn pause(&mut self, state: &mut State, cooperative: bool) -> Result<()> {
        restore_for_pause(cooperative, || self.restore_output());

        self.begin_pause(state);
        self.clips.reset(&self.plan.card);
        state.clear_scanout(&self.plan.card);
        state.planes = None;
        if let Err(error) = self.poll.unwatch(self.plan.card.as_fd()) {
            stilra_log::warn!("kms", "pause: unwatch card failed: {error}");
        }
        self.release_inputs(state);
        if let Err(error) = self.cancel_repaint() {
            stilra_log::warn!("kms", "pause: cancel repaint failed: {error}");
        }
        Ok(())
    }

    /// HDR replaces only display resources; the card/input watches stay registered.
    pub(super) fn disarm_for_replacement(&self) -> Result<()> {
        disarm(self.deadline, || self.timer.set_at(0))?;
        Ok(())
    }
}
