//! One absolute monotonic deadline on a timerfd.

use std::os::fd::{AsFd, BorrowedFd};

use stilra_sys::event::{Poll, Timer};

use crate::Error;

/// Earliest timerfd expiry; zero would disarm the timer.
const EARLIEST_EXPIRY_NS: u64 = 1;

/// A timer that wakes the app's poll at one absolute `CLOCK_MONOTONIC` time.
///
/// [`set`](Self::set) makes no syscall when the deadline is unchanged, and
/// an unarmed deadline never wakes the loop.
///
/// ```no_run
/// use stilra_wlclient::Deadline;
/// use stilra_wlclient::{Poll, monotonic_ns};
///
/// const TIMER: u64 = 2;
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let poll = Poll::new()?;
/// let mut deadline = Deadline::new()?;
/// deadline.watch(&poll, TIMER)?;
///
/// let next_slide = monotonic_ns() + 30_000_000_000;
/// deadline.set(Some(next_slide))?;
/// deadline.set(Some(next_slide))?; // unchanged: no syscall
///
/// if poll.wait()? == TIMER {
///     deadline.fire()?;
/// }
///
/// deadline.set(None)?; // disarm while idle
/// # Ok(())
/// # }
/// ```
pub struct Deadline {
    timer: Timer,
    /// Time the timer is armed for, in nanoseconds.
    armed: Option<u64>,
}

impl Deadline {
    pub fn new() -> Result<Self, Error> {
        Ok(Self {
            timer: Timer::new()?,
            armed: None,
        })
    }

    /// Report expiry as `token` in `poll`.
    pub fn watch(&self, poll: &Poll, token: u64) -> Result<(), Error> {
        poll.watch(self.as_fd(), token)?;

        Ok(())
    }

    /// Arm for monotonic time `at` in nanoseconds, or disarm with `None`.
    ///
    /// A time already past expires at once.
    pub fn set(&mut self, at: Option<u64>) -> Result<(), Error> {
        if at == self.armed {
            return Ok(());
        }

        match at {
            Some(time) => self.timer.set_at(time.max(EARLIEST_EXPIRY_NS))?,
            None => self.timer.set(0)?,
        }

        self.armed = at;

        Ok(())
    }

    /// The armed time, if any.
    pub fn armed(&self) -> Option<u64> {
        self.armed
    }

    /// Acknowledge an expiry reported by the poll; the deadline is unarmed afterwards.
    pub fn fire(&mut self) -> Result<(), Error> {
        self.timer.consume()?;
        self.armed = None;

        Ok(())
    }
}

impl AsFd for Deadline {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.timer.as_fd()
    }
}
