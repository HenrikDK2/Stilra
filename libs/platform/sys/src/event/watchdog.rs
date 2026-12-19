//! Process-wide stall watchdog: the loop publishes a monotonic "dispatch
//! started at" stamp and one coarse thread kills the process when it is old.
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Acquire, Ordering::Release},
    },
    thread::{Builder, JoinHandle},
    time::Duration,
};

use super::Poll;

/// asm-generic/signal.h `SIGALRM`: the shutdown thread consumes it, runs the
/// shutdown deadline and exits with status 142.
const SIGALRM: i32 = 14;

const NANOSECONDS_PER_MICROSECOND: u64 = 1_000;

/// Stamp value while the loop is idle in a blocking wait.
const IDLE: u64 = 0;

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

struct Shared {
    /// Monotonic ns of the last dispatch start or progress mark; `IDLE` while
    /// the loop blocks waiting for events.
    stamp: AtomicU64,
    stopped: AtomicBool,
}

/// Kills the process when one dispatch runs longer than the timeout.
///
/// The loop writes an atomic stamp (no syscall per turn). A background thread
/// wakes every `timeout / 2` on CLOCK_MONOTONIC, which does not count
/// suspend, and raises SIGALRM when the stamp is non-zero and older than the
/// timeout. A stall is detected within `timeout + timeout / 2` of the last
/// stamp; an idle loop or one making progress is never killed.
pub struct StallWatchdog {
    shared: Arc<Shared>,
    clock: fn() -> u64,
    thread: Option<JoinHandle<()>>,
}

impl StallWatchdog {
    pub fn new(micros: u32) -> io::Result<Self> {
        Self::with(micros, crate::time::monotonic_ns, || {
            // SAFETY: kill takes no pointers; SIGALRM to this process is
            // consumed by the shutdown thread's sigwait, or ends the process
            // by default action when no shutdown thread exists.
            unsafe {
                kill(std::process::id() as i32, SIGALRM);
            }
        })
    }

    fn with(
        micros: u32,
        clock: fn() -> u64,
        on_stall: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let timeout = u64::from(micros.max(1)) * NANOSECONDS_PER_MICROSECOND;
        let interval = Duration::from_nanos(timeout / 2);
        let shared = Arc::new(Shared {
            stamp: AtomicU64::new(IDLE),
            stopped: AtomicBool::new(false),
        });
        let seen = shared.clone();
        let thread = Builder::new().name("wm-watchdog".into()).spawn(move || {
            loop {
                std::thread::park_timeout(interval);

                if seen.stopped.load(Acquire) {
                    return;
                }

                let stamp = seen.stamp.load(Acquire);

                if stamp != IDLE && clock().saturating_sub(stamp) >= timeout {
                    on_stall();
                    return;
                }
            }
        })?;

        Ok(Self {
            shared,
            clock,
            thread: Some(thread),
        })
    }

    /// Mark progress: the stall timeout counts from now.
    pub fn restart(&self) {
        self.shared.stamp.store((self.clock)().max(1), Release);
    }

    /// Wait for the next ready token while the stamp tracks dispatch time.
    pub fn wait(&self, poll: &Poll) -> io::Result<u64> {
        let mut token = 0;
        let _ = self.wait_batch(poll, std::slice::from_mut(&mut token))?;
        Ok(token)
    }

    /// Wait for a batch of ready tokens while the stamp tracks dispatch time.
    pub fn wait_batch(&self, poll: &Poll, out: &mut [u64]) -> io::Result<usize> {
        // Events kept arriving: the loop is busy, not stalled.
        let count = poll.next_batch(0, out)?;

        if count > 0 {
            self.restart();
            return Ok(count);
        }

        self.shared.stamp.store(IDLE, Release);
        let count = poll.wait_batch(out)?;
        self.restart();

        Ok(count)
    }
}

impl Drop for StallWatchdog {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Release);

        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
