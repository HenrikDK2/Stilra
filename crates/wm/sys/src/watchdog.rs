use super::Poll;
use std::io;

unsafe extern "C" {
    fn setitimer(which: i32, new: &[i64; 4], old: *mut [i64; 4]) -> i32;
}

/// Process-wide ITIMER_REAL. The shutdown thread consumes its SIGALRM.
pub struct StallWatchdog {
    last_arm: std::cell::Cell<u64>,
    timer: [i64; 4],
    refresh_ns: u64,
}
impl StallWatchdog {
    pub fn start(micros: u32) -> Self {
        let micros = micros.max(1);
        let watchdog = Self {
            last_arm: std::cell::Cell::new(0),
            // Linux x86_64 itimerval: interval and one-shot value, each (sec, usec).
            timer: [
                0,
                0,
                (micros / 1_000_000).into(),
                (micros % 1_000_000).into(),
            ],
            refresh_ns: u64::from(micros) * 100,
        };
        watchdog.restart();
        watchdog
    }
    pub fn restart(&self) {
        self.arm(crate::time::monotonic_ns());
    }
    fn arm(&self, now: u64) {
        // SAFETY: Initialized Linux itimerval; no old value requested.
        unsafe {
            setitimer(0, &self.timer, std::ptr::null_mut());
        }
        self.last_arm.set(now);
    }
    fn disarm(&self) {
        // SAFETY: A zero itimerval cancels the process timer; no old value requested.
        unsafe {
            setitimer(0, &[0; 4], std::ptr::null_mut());
        }
    }
    pub fn wait(&self, poll: &Poll) -> io::Result<u64> {
        // Keep the timer across ready events. Disarm only at the idle boundary.
        if let Some(token) = poll.next(0)? {
            let now = crate::time::monotonic_ns();
            if now - self.last_arm.get() >= self.refresh_ns {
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
