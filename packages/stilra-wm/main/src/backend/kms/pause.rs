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

impl Session<'_> {
    fn begin_pause(&mut self, state: &mut State) {
        self.phase = Phase::Paused;
        self.retry_flip.cancel();

        self.vblank.cancel(state);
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
        if cooperative {
            self.restore_output()?;
        }

        self.begin_pause(state);
        self.poll.unwatch(self.plan.card.as_fd())?;
        self.release_inputs(state);
        self.cancel_repaint()?;
        Ok(())
    }

    /// HDR replaces only display resources; the card/input watches stay registered.
    pub(super) fn disarm_for_replacement(&self) -> Result<()> {
        disarm(self.deadline, || self.timer.set_at(0))?;
        Ok(())
    }
}
