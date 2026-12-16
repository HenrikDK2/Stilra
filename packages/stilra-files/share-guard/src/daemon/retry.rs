//! When the firewall refuses an update the guard keeps running, closed, and
//! tries again after a growing pause; no other timer exists.
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};
use stilra_sys::event::Timer;

const FIRST_SECS: u64 = 1;
const LAST_SECS: u64 = 60;

pub struct Retry {
    timer: Timer,
    secs: u64,
}

impl Retry {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            timer: Timer::new()?,
            secs: 0,
        })
    }

    /// A refused update: try again after the next pause.
    pub fn failed(&mut self) {
        self.secs = (self.secs * 2).clamp(FIRST_SECS, LAST_SECS);
        let _ = self.timer.set(self.secs * 1_000_000_000);
    }

    /// Expire once after `secs`, leaving the backoff alone.
    pub fn after(&self, secs: u64) {
        let _ = self.timer.set(secs * 1_000_000_000);
    }

    pub fn succeeded(&mut self) {
        self.secs = 0;
    }

    pub fn expired(&mut self) -> io::Result<()> {
        self.timer.consume()
    }

    pub fn secs(&self) -> u64 {
        self.secs
    }
}

impl AsFd for Retry {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.timer.as_fd()
    }
}

#[cfg(test)]
mod tests {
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
