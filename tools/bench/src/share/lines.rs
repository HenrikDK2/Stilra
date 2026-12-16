//! Line reader with a deadline for the share-real consumer.
//!
//! The pipe stays open for the whole run (a dropped reader kills the client with SIGPIPE).

use crate::common::Result;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const WATCHDOG_TICK: Duration = Duration::from_millis(20);

fn epoch() -> Instant {
    static EPOCH: OnceLock<Instant> = OnceLock::new();

    *EPOCH.get_or_init(Instant::now)
}

fn now_ns() -> u64 {
    epoch().elapsed().as_nanos() as u64 + 1
}

/// Deadline shared with the watchdog; the reader never leaves the calling thread.
struct Deadline {
    at: AtomicU64,
    expired: AtomicBool,
}

/// Blocking line reader on the calling thread, like the Python driver's pipe reads.
///
/// Reading on the caller keeps the wake-up path to one hop; a forwarding thread adds a scheduler
/// hop that shifts the injection phase of the next key under CPU load. A watchdog kills the
/// child when a read outlives its deadline, which closes the pipe and ends the read. The pipe
/// stays open while this value lives (a dropped reader kills the client with SIGPIPE).
pub struct Lines {
    reader: RefCell<BufReader<Box<dyn Read + Send>>>,
    deadline: Arc<Deadline>,
}

impl Lines {
    pub fn spawn(stream: impl Read + Send + 'static, pid: u32) -> Lines {
        let deadline = Arc::new(Deadline {
            at: AtomicU64::new(0),
            expired: AtomicBool::new(false),
        });
        let watched = Arc::clone(&deadline);
        std::thread::spawn(move || {
            while Arc::strong_count(&watched) > 1 {
                std::thread::sleep(WATCHDOG_TICK);
                let at = watched.at.load(Ordering::Relaxed);

                if at != 0 && now_ns() > at {
                    watched.expired.store(true, Ordering::Relaxed);
                    let _ = Command::new("kill")
                        .args(["-KILL", &pid.to_string()])
                        .stderr(Stdio::null())
                        .status();
                    watched.at.store(0, Ordering::Relaxed);
                }
            }
        });

        Lines {
            reader: RefCell::new(BufReader::new(Box::new(stream))),
            deadline,
        }
    }

    /// Next line within `timeout`.
    pub fn next(&self, timeout: Duration, what: &str) -> Result<String> {
        self.deadline
            .at
            .store(now_ns() + timeout.as_nanos() as u64, Ordering::Relaxed);
        let mut raw = Vec::new();
        let read = self.reader.borrow_mut().read_until(b'\n', &mut raw);
        self.deadline.at.store(0, Ordering::Relaxed);

        if self.deadline.expired.load(Ordering::Relaxed) {
            return Err(format!("timed out waiting for {what}"));
        }

        match read {
            Ok(0) | Err(_) => Err(format!("{what}: client closed output")),
            Ok(_) => Ok(String::from_utf8_lossy(&raw).trim().to_owned()),
        }
    }
}
