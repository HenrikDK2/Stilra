//! The time between two display sessions.

use super::super::plan::{Plan, Result};
use super::Wait;
use std::{io, os::fd::OwnedFd};
use stilra_sys::event::{Poll, Timer};

/// Wakeup of the next attempt at the display.
pub(in crate::backend::kms) const TOKEN: u64 = (1 << 55) + 7;

/// What the session that left the display keeps for the next one.
pub(in crate::backend::kms) struct Left {
    pub(super) plan: Plan,
    /// The card logind gave back, while no session could be opened on it.
    card: Option<OwnedFd>,
    wait: Wait,
    /// Wakes the loop for `wait`; missing when the timer could not be made.
    retry: Option<Timer>,
}

impl Left {
    pub(super) fn new(plan: Plan, poll: &Poll) -> Self {
        let retry = Timer::registered(poll, TOKEN)
            .inspect_err(|error| stilra_log::warn!("kms", "no timer for the next resume: {error}"))
            .ok();

        Self {
            plan,
            card: None,
            wait: Wait::default(),
            retry,
        }
    }

    fn rearm(&mut self) -> io::Result<()> {
        match (self.wait.rearm(), &self.retry) {
            (Some(at), Some(retry)) => retry.set_at(at),
            _ => Ok(()),
        }
    }

    /// Keeps `card` for another attempt; `error` is why this one failed.
    pub(super) fn put_off(
        &mut self,
        card: OwnedFd,
        error: Box<dyn std::error::Error>,
    ) -> Result<()> {
        if self.retry.is_none() {
            return Err(error);
        }

        stilra_log::event!(
            self.wait.warn_level(),
            "kms",
            output = self.plan.name,
            "cannot set up the returned display, trying again: {error}"
        );
        self.card = Some(card);
        self.wait.refused(stilra_sys::time::monotonic_ns());
        Ok(self.rearm()?)
    }

    /// The kept card when its next attempt is due.
    pub(super) fn take_due(&mut self) -> Option<OwnedFd> {
        self.card
            .take_if(|_| self.wait.due(stilra_sys::time::monotonic_ns))
    }

    /// Another session has the card again.
    pub(super) fn revoke(&mut self) -> io::Result<()> {
        self.card = None;
        self.wait.stop();
        self.rearm()
    }
}
