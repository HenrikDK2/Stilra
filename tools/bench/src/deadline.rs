//! Time budget of one scenario (port of bench_deadline.scenario_deadline).
//!
//! When the budget runs out every live session's process groups are killed and the tool exits
//! with `<label> stalled`, as the Python SIGALRM handler did.

use crate::session::GROUPS;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(100);

/// Armed on creation, disarmed on drop.
pub struct Deadline {
    done: Arc<AtomicBool>,
}

impl Deadline {
    pub fn arm(seconds: u64, label: &str) -> Deadline {
        Self::after(Duration::from_secs(seconds), label)
    }

    fn after(budget: Duration, label: &str) -> Deadline {
        let done = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&done);
        let label = label.to_owned();
        let limit = Instant::now() + budget;

        std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                if Instant::now() >= limit {
                    expire(&label);
                }

                std::thread::sleep(POLL);
            }
        });

        Deadline { done }
    }
}

impl Drop for Deadline {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
    }
}

fn expire(label: &str) -> ! {
    let groups = GROUPS.lock().map(|g| g.clone()).unwrap_or_default();

    for group in groups {
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{group}")])
            .stderr(Stdio::null())
            .status();
    }

    eprintln!("error: {label} stalled");

    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_disarms_the_watchdog() {
        let deadline = Deadline::after(POLL, "test");
        drop(deadline);
        // An armed watchdog would end the process at its first poll past the budget.
        std::thread::sleep(4 * POLL);
    }
}
