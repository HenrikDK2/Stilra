//! Child processes of a stage-2 session: line readers with a deadline.
//!
//! The pipe stays open for the whole run (a dropped reader kills the client with SIGPIPE).

use crate::common::Result;
use std::cell::RefCell;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// `redraw` lines seen from activate-frames clients.
pub static REDRAWS: AtomicUsize = AtomicUsize::new(0);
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

    /// Read until a line equals `expected` (or starts with it when `prefix`); `None` takes any.
    pub fn receive(
        &self,
        expected: Option<&str>,
        timeout: Duration,
        prefix: bool,
        name: &str,
    ) -> Result<String> {
        let end = Instant::now() + timeout;

        loop {
            let left = end.saturating_duration_since(Instant::now());
            let what = format!("{} from {name}", expected.unwrap_or("send timestamp"));
            let line = self.next(left, &what)?;

            if line == "redraw" {
                REDRAWS.fetch_add(1, Ordering::Relaxed);
            }

            let hit = match expected {
                None => true,
                Some(text) if prefix => line.starts_with(text),
                Some(text) => line == text,
            };

            if hit {
                return Ok(line);
            }
        }
    }
}

/// A spawned child with the pipes the benchmark asked for.
pub struct Kid {
    pub child: Child,
    pub name: String,
    pub stdin: Option<ChildStdin>,
    pub out: Option<Lines>,
    pub err: Option<Lines>,
}

impl Kid {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    fn lines(&self) -> Result<&Lines> {
        self.out
            .as_ref()
            .ok_or_else(|| "child has no stdout pipe".to_owned())
    }

    pub fn receive(&self, expected: Option<&str>, timeout: Duration) -> Result<String> {
        self.lines()?.receive(expected, timeout, false, &self.name)
    }

    pub fn write(&mut self, text: &str) -> Result<()> {
        let stdin = self.stdin.as_mut().ok_or("child has no stdin pipe")?;

        stdin
            .write_all(text.as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|e| e.to_string())
    }
}
