//! When the firewall refuses an update the guard keeps running, closed, and
//! tries again after a growing pause; no other timer exists.
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_sys::{event::Timer, time::monotonic_ns};

const FIRST_SECS: u64 = 1;
const LAST_SECS: u64 = 60;
const NANOS: u64 = 1_000_000_000;

pub struct Retry {
    timer: Timer,
    secs: u64,
    /// Monotonic nanoseconds of the pending expiry.
    due: Option<u64>,
}

impl Retry {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            timer: Timer::new()?,
            secs: 0,
            due: None,
        })
    }

    /// A refused update: try again after the next pause.
    pub fn failed(&mut self) {
        self.secs = (self.secs * 2).clamp(FIRST_SECS, LAST_SECS);
        self.after(self.secs);
    }

    /// Expire after `secs` at the latest, leaving the backoff alone. One timer serves
    /// every waiter, so a longer pause never postpones a shorter one.
    pub fn after(&mut self, secs: u64) {
        let pause = secs * NANOS;
        let due = monotonic_ns().saturating_add(pause);

        if self.due.is_none_or(|pending| due < pending) {
            if let Err(error) = self.timer.set(pause) {
                stilra_log::warn!(
                    "retry",
                    secs = secs,
                    error = error,
                    "could not arm retry timer"
                );
            }
            self.due = Some(due);
        }
    }

    pub fn succeeded(&mut self) {
        self.secs = 0;
    }

    pub fn expired(&mut self) -> io::Result<()> {
        self.due = None;
        self.timer.consume()
    }

    pub fn secs(&self) -> u64 {
        self.secs
    }

    /// Whole seconds until the pending expiry, rounded up.
    #[cfg(test)]
    pub fn left(&self) -> Option<u64> {
        let left = self.due?.saturating_sub(monotonic_ns());
        Some(left.div_ceil(NANOS))
    }
}

impl AsFd for Retry {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.timer.as_fd()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn pauses_double_up_to_a_minute_and_start_over_after_success() {
        let mut retry = Retry::new().unwrap();
        let mut seen = Vec::new();
        for _ in 0..8 {
            retry.failed();
            seen.push(retry.secs());
        }
        assert_eq!(seen, [1, 2, 4, 8, 16, 32, 60, 60]);
        retry.succeeded();
        retry.failed();
        assert_eq!(retry.secs(), 1);
    }
}
