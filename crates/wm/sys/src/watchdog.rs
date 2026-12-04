use super::Poll;
use std::io;

unsafe extern "C" {
    fn alarm(seconds: u32) -> u32;
}

/// Process-wide ITIMER_REAL. The shutdown thread consumes its SIGALRM.
pub struct StallWatchdog {
    last_arm: std::cell::Cell<u64>,
    seconds: u32,
}
impl StallWatchdog {
    pub fn start(seconds: u32) -> Self {
        let watchdog = Self {
            last_arm: std::cell::Cell::new(0),
            seconds,
        };
        watchdog.restart();
        watchdog
    }
    pub fn restart(&self) {
        self.arm(crate::time::monotonic_ns());
    }
    fn arm(&self, now: u64) {
        // SAFETY: alarm sets this process's one-shot timer and takes no pointers.
        unsafe {
            alarm(self.seconds);
        }
        self.last_arm.set(now);
    }
    fn disarm(&self) {
        // SAFETY: zero cancels the process timer.
        unsafe {
            alarm(0);
        }
    }
    pub fn wait(&self, poll: &Poll) -> io::Result<u64> {
        // Keep the timer across ready events. Disarm only at the idle boundary.
        if let Some(token) = poll.next(0)? {
            let now = crate::time::monotonic_ns();
            if now - self.last_arm.get() >= 1_000_000_000 {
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
