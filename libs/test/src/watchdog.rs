use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

/// Exit status of a test process killed by its watchdog (as `timeout(1)`).
const HUNG_EXIT_CODE: i32 = 124;

/// Ends the whole test process if it is still alive after a deadline.
///
/// For flows that can hang with no wait of their own to time out, such as a
/// blocking `accept`. Dropping the guard before the deadline disarms it. The
/// deadline only fails a hung test; it is never waited on in a passing run.
///
/// ```
/// use stilra_test::Watchdog;
/// use std::time::Duration;
///
/// let _watchdog = Watchdog::start("example flow", Duration::from_secs(30));
/// // The flow runs here; dropping the guard disarms the watchdog.
/// ```
pub struct Watchdog {
    disarm: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Watchdog {
    /// Arms a watchdog named `label` that fires after `deadline`.
    pub fn start(label: &str, deadline: Duration) -> Self {
        let (disarm, armed) = mpsc::channel::<()>();
        let label = label.to_owned();
        let thread = std::thread::spawn(move || {
            if armed.recv_timeout(deadline) == Err(RecvTimeoutError::Timeout) {
                eprintln!("watchdog: {label} hung for {deadline:?}");
                std::process::exit(HUNG_EXIT_CODE);
            }
        });

        Self {
            disarm: Some(disarm),
            thread: Some(thread),
        }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        // Closing the channel wakes the thread with `Disconnected`.
        self.disarm.take();

        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
