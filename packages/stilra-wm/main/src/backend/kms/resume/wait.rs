//! When a session without a display looks for one again.

/// The kernel can drop the uevent of a connector that a probe already saw.
pub(super) const RETRY_NS: u64 = 1_000_000_000;

/// Longest time between two attempts on an output that keeps refusing its first frame.
pub(super) const REFUSED_NS: u64 = 30_000_000_000;

/// What a session still waits for.
#[derive(Default)]
pub(in crate::backend::kms) struct Wait {
    /// No output to show; the time of the next look for one.
    look_at: Option<u64>,
    /// Input devices could not be opened; the time of the next attempt.
    inputs_at: Option<u64>,
    /// What the timer is set to.
    armed: Option<u64>,
    /// No frame reached the screen since the resume.
    returning: bool,
    /// First frames refused since one reached the screen.
    pub(super) refusals: u32,
}

impl Wait {
    pub(in crate::backend::kms) fn active(&self) -> bool {
        self.look_at.is_some()
    }

    /// Whether no frame reached the screen since the display was found.
    pub(super) fn returning(&self) -> bool {
        self.returning
    }

    pub(in crate::backend::kms) fn presented(&mut self) {
        self.returning = false;
        self.refusals = 0;
    }

    /// The level of what goes wrong with a frame: once a display refused its first one, every
    /// further attempt would only repeat the warning.
    pub(in crate::backend::kms) fn warn_level(&self) -> stilra_log::Level {
        if self.refusals == 0 {
            stilra_log::Level::Warn
        } else {
            stilra_log::Level::Debug
        }
    }

    pub(in crate::backend::kms) fn look_now(&mut self) {
        if let Some(at) = &mut self.look_at {
            *at = 0;
        }
    }

    pub(in crate::backend::kms) fn due(&self, now: impl FnOnce() -> u64) -> bool {
        self.look_at.is_some_and(|at| at <= now())
    }

    pub(super) fn stop(&mut self) {
        self.look_at = None;
    }

    pub(in crate::backend::kms) fn put_off(&mut self, now: u64) {
        self.look_at = Some(now.saturating_add(RETRY_NS));
    }

    /// The output refused its first frame: the next attempts come ever later.
    pub(in crate::backend::kms) fn refused(&mut self, now: u64) {
        let delay = RETRY_NS << self.refusals.min(5);
        self.look_at = Some(now.saturating_add(delay.min(REFUSED_NS)));
        self.refusals = self.refusals.saturating_add(1);
    }

    /// The error of a first frame that gets another attempt; every other error stays one.
    pub(super) fn forgive<E>(
        &mut self,
        drawn: std::result::Result<(), E>,
        now: impl FnOnce() -> u64,
    ) -> std::result::Result<Option<E>, E> {
        match drawn {
            Ok(()) => Ok(None),
            Err(error) if self.returning => {
                self.refused(now());
                Ok(Some(error))
            }
            Err(error) => Err(error),
        }
    }

    pub(in crate::backend::kms) fn put_off_inputs(&mut self, now: u64) {
        self.inputs_at = Some(now.saturating_add(RETRY_NS));
    }

    /// Whether to open input devices again; an attempt that fails puts off the next one.
    pub(super) fn take_inputs(&mut self, now: impl FnOnce() -> u64) -> bool {
        let due = self.inputs_at.is_some_and(|at| at <= now());

        if due {
            self.inputs_at = None;
        }

        due
    }

    /// The time to set the timer to when it changed, 0 to stop it. Without it a still screen
    /// sleeps through the next look.
    pub(super) fn rearm(&mut self) -> Option<u64> {
        let next = self.look_at.into_iter().chain(self.inputs_at).min();

        if next == self.armed {
            return None;
        }

        self.armed = next;
        // 0 stops the timer: a look that is due now gets the earliest time instead.
        Some(next.map_or(0, |at| at.max(1)))
    }

    pub(in crate::backend::kms) fn found(&mut self) {
        self.look_at = None;
        self.returning = true;
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
