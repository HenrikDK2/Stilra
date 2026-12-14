//! Pausing for VT handoff and preparing a same-owner HDR session replacement.
use super::{Phase, Session, plan::Result, timing};
use crate::state::State;
use std::{io, os::fd::AsFd};

#[cfg(test)]
#[path = "pause_tests.rs"]
mod tests;

/// Prepare without releasing input, callbacks or the active session owner.
fn prepare(
    (deadline, due): (&mut Option<u64>, &mut bool),
    disarm: impl FnOnce() -> io::Result<()>,
    unwatch: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if deadline.is_some() {
        disarm()?;
    }
    *deadline = None;

    if let Err(error) = unwatch() {
        // The card remains watched. Existing flips/callbacks still gate drawing;
        // once they complete, one eager repaint replaces the disarmed deadline.
        *due = true;
        return Err(error);
    }

    *due = false;
    Ok(())
}

pub(super) fn take_after_pause<T>(
    active: &mut Option<T>,
    pause: impl FnOnce(&mut T) -> std::result::Result<(), String>,
) -> std::result::Result<T, String> {
    pause(active.as_mut().ok_or("display not active")?)?;
    active.take().ok_or_else(|| "display not active".into())
}

impl Session<'_> {
    fn begin_pause(&mut self, state: &mut State) {
        self.phase = Phase::Paused;
        self.retry_flip.cancel();

        if self.callback_vblank.take().is_some() {
            timing::cancel_callback_vblank(state);
        }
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

    /// HDR keeps the DRM owner and inherits its original restore values. The next
    /// modeset applies the new signalling directly, without restoring in between.
    pub(super) fn pause_for_replacement(&mut self, state: &mut State) -> Result<()> {
        prepare(
            (&mut self.deadline, &mut self.due),
            || self.timer.set_at(0),
            || self.poll.unwatch(self.plan.card.as_fd()),
        )?;
        self.begin_pause(state);
        self.release_inputs(state);
        Ok(())
    }
}
