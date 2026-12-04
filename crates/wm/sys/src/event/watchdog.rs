//! Process-wide stall watchdog on ITIMER_REAL.
use std::{cell::Cell, io};

use super::Poll;

/// `ITIMER_REAL` from linux/time.h: counts wall time and raises SIGALRM.
const ITIMER_REAL: i32 = 0;

const MICROSECONDS_PER_SECOND: u32 = 1_000_000;

/// Re-arm interval in nanoseconds per microsecond of timeout: 1000 / 10,
/// so busy loops re-arm at most once per tenth of the timeout.
const REFRESH_NS_PER_TIMEOUT_US: u64 = 100;

/// `struct timeval` on LP64 Linux.
#[repr(C)]
#[derive(Default)]
struct Timeval {
    seconds: i64,
    microseconds: i64,
}

/// `struct itimerval`. A zero `interval` makes the timer one-shot and a zero
/// `value` disarms it.
#[repr(C)]
#[derive(Default)]
struct Itimerval {
    interval: Timeval,
    value: Timeval,
}

unsafe extern "C" {
    fn setitimer(which: i32, new: *const Itimerval, old: *mut Itimerval) -> i32;
}

/// Process-wide ITIMER_REAL. The shutdown thread consumes its SIGALRM.
///
/// The timer runs while events are dispatched and is disarmed only while the
/// loop is idle, so a dispatch that stalls past the timeout kills the process.
pub struct StallWatchdog {
    /// Monotonic time of the last arm, or 0 before the first.
    last_arm: Cell<u64>,
    /// One-shot timeout loaded on every arm.
    timeout: Itimerval,
    /// Minimum time between re-arms while events keep arriving.
    refresh_ns: u64,
}

impl StallWatchdog {
    pub fn new(micros: u32) -> Self {
        let micros = micros.max(1);
        Self {
            last_arm: Cell::new(0),
            timeout: Itimerval {
                interval: Timeval::default(),
                value: Timeval {
                    seconds: (micros / MICROSECONDS_PER_SECOND).into(),
                    microseconds: (micros % MICROSECONDS_PER_SECOND).into(),
                },
            },
            refresh_ns: u64::from(micros) * REFRESH_NS_PER_TIMEOUT_US,
        }
    }

    pub fn restart(&self) {
        self.arm(crate::time::monotonic_ns());
    }

    fn arm(&self, now: u64) {
        // SAFETY: `timeout` is an initialized itimerval the kernel only
        // reads; no old value is requested.
        unsafe {
            setitimer(ITIMER_REAL, &self.timeout, std::ptr::null_mut());
        }

        self.last_arm.set(now);
    }

    fn disarm(&self) {
        // SAFETY: a zero itimerval cancels the process timer; no old value
        // is requested.
        unsafe {
            setitimer(ITIMER_REAL, &Itimerval::default(), std::ptr::null_mut());
        }
    }

    /// Wait for the next ready token while keeping the watchdog armed
    /// during dispatch.
    pub fn wait(&self, poll: &Poll) -> io::Result<u64> {
        // Keep the timer across ready events. Disarm only at the idle boundary.
        if let Some(token) = poll.next(0)? {
            let now = crate::time::monotonic_ns();
            let last_arm = self.last_arm.get();

            if last_arm == 0 || now - last_arm >= self.refresh_ns {
                self.arm(now);
            }

            return Ok(token);
        }

        self.disarm();
        let token = poll.wait()?;
        self.restart();

        Ok(token)
    }
}

impl Drop for StallWatchdog {
    fn drop(&mut self) {
        self.disarm();
    }
}
