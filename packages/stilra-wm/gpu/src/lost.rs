//! Device-lost fallback: the Vulkan renderer is dropped, rebuilt on lavapipe at once
//! (`fallback.rs`) from the surface pixels, and the GPU comes back after a backoff.
use crate::COMPLETE;
use std::cell::Cell;
use std::io::{self, Error, ErrorKind, Result};
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use stilra_sys::event::{Poll, Timer};

/// Poll token of the retry timer.
pub const RETRY: u64 = COMPLETE + 1;

/// Where a simulated device loss strikes (`WM_TEST_DEVICE_LOST`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Point {
    /// Recording and queue submission of a frame.
    Submit,
    /// Completion of a submitted frame.
    Fence,
    /// Import of a client dma-buf for sampling.
    Import,
    /// Copier read of a client dma-buf.
    Copy,
}

/// `WM_TEST_DEVICE_LOST=<submit|fence|import|copy>:<trigger file>`: the first
/// time the point is reached while the file exists, the file is removed and the
/// point fails like a lost device. Unset, every check is one empty `Option` test.
struct Simulation {
    point: Point,
    trigger: PathBuf,
}

impl Simulation {
    fn from_env() -> Option<Self> {
        let value = stilra_sys::fixture_var!("WM_TEST_DEVICE_LOST")?
            .into_string()
            .ok()?;
        let (name, trigger) = value.split_once(':')?;

        let point = match name {
            "submit" => Point::Submit,
            "fence" => Point::Fence,
            "import" => Point::Import,
            "copy" => Point::Copy,
            _ => return None,
        };

        Some(Self {
            point,
            trigger: trigger.into(),
        })
    }
}

thread_local! {
    static SIMULATION: Cell<Option<Simulation>> = Cell::new(Simulation::from_env());
}

/// Test builds (`testing`): arms the hook on this thread without the environment;
/// the in-process fixture's compositor runs on the test thread.
#[cfg(feature = "testing")]
pub fn simulate(point: Point, trigger: PathBuf) {
    SIMULATION.set(Some(Simulation { point, trigger }));
}

/// Fails like `VK_ERROR_DEVICE_LOST` when the test hook is armed for `point`.
pub fn check(point: Point) -> Result<()> {
    let Some(simulation) = SIMULATION.take() else {
        return Ok(());
    };

    if simulation.point != point || !simulation.trigger.exists() {
        SIMULATION.set(Some(simulation));

        return Ok(());
    }

    if let Err(error) = std::fs::remove_file(&simulation.trigger) {
        stilra_log::warn!("renderer", "gpu: disarm simulated loss: {error}");
    }

    Err(Error::new(
        ErrorKind::BrokenPipe,
        "simulated VK_ERROR_DEVICE_LOST",
    ))
}

/// Notify the private device-loss fixture after a renderer transition.
pub fn notify_fixture(event: &[u8]) -> Result<()> {
    let Some(path) = stilra_sys::fixture_var!("WM_TEST_DEVICE_LOST_EVENTS") else {
        return Ok(());
    };

    let socket = UnixDatagram::unbound()?;
    socket.set_nonblocking(true)?;
    socket.send_to(event, PathBuf::from(path))?;

    Ok(())
}

/// How often and how soon Vulkan is retried after a loss
/// (`--gpu-retry COUNT[:SECONDS]`).
#[derive(Clone, Copy)]
pub struct Retry {
    pub count: u32,
    pub seconds: u32,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            count: 1,
            seconds: 5,
        }
    }
}

impl std::str::FromStr for Retry {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let (count, seconds) = value.split_once(':').unwrap_or((value, "5"));
        let invalid = "expected --gpu-retry COUNT[:SECONDS]";

        Ok(Self {
            count: count.parse().map_err(|_| invalid)?,
            seconds: seconds.parse().map_err(|_| invalid)?,
        })
    }
}

/// What it takes to bring the renderer back after a loss.
pub struct Recovery {
    retries_left: u32,
    delay_ns: u64,
    timer: Option<Timer>,
    /// The renderer is the lavapipe fallback of a lost device.
    pub fallback: bool,
    /// Backend the GPU is reopened for (its render node choice).
    backend: &'static str,
}

impl Recovery {
    /// Recovery of a renderer opened for `backend`. `scale` divides the retry
    /// delay like every product timeout (`WM_TEST_TIME_SCALE`).
    pub fn new(retry: Retry, backend: &str, scale: u32) -> Self {
        Self {
            retries_left: retry.count,
            delay_ns: u64::from(retry.seconds) * 1_000_000_000 / u64::from(scale),
            timer: None,
            fallback: false,
            backend: if backend == "kms" { "kms" } else { "headless" },
        }
    }

    /// No retry planned (none configured, or the loss would repeat).
    pub fn none() -> Self {
        Self {
            retries_left: 0,
            delay_ns: 0,
            timer: None,
            fallback: false,
            backend: "kms",
        }
    }

    /// The retry timer fired: spends one retry and names the backend to reopen
    /// the GPU for. `None` for a spurious wakeup.
    pub fn due(&mut self) -> Result<Option<&'static str>> {
        if !self.consume_due()? {
            return Ok(None);
        }

        self.retries_left = self.retries_left.saturating_sub(1);

        Ok(Some(self.backend))
    }

    /// Spends one retry at once, for a session that has no software renderer to wait on;
    /// `None` when none is left.
    pub fn now(&mut self) -> Option<&'static str> {
        self.retries_left = self.retries_left.checked_sub(1)?;

        // The planned retry would replace the renderer this one opens.
        if let Some(timer) = &self.timer
            && let Err(error) = timer.set(0)
        {
            stilra_log::warn!("renderer", "gpu: retry timer: {error}");
        }

        Some(self.backend)
    }

    /// Drains the retry timer. `false` for a spurious wakeup (timer not expired).
    fn consume_due(&mut self) -> Result<bool> {
        self.timer.as_ref().map_or(Ok(true), Timer::expired)
    }

    pub fn arm(&mut self, poll: &Poll) -> Result<()> {
        if self.retries_left == 0 {
            return Ok(());
        }

        let timer = match &self.timer {
            Some(timer) => timer,
            None => self.timer.insert(Timer::registered(poll, RETRY)?),
        };

        timer.set(self.delay_ns.max(1))
    }
}

/// Whether the renderer is the lavapipe fallback of a lost device.
pub fn fallback(recovery: &Option<Recovery>) -> bool {
    recovery.as_ref().is_some_and(|r| r.fallback)
}

/// Cause reported when an import found the device lost.
pub fn import_error() -> Error {
    Error::new(ErrorKind::BrokenPipe, "dma-buf import")
}

/// An import that reports a lost device marks the renderer lost; its commit
/// keeps the copier path and the next compose falls back.
pub fn is_lost(error: &io::Error) -> bool {
    error.kind() == ErrorKind::BrokenPipe
}

/// A lost device heals by reopening Vulkan, and a shortage of memory or descriptors or a
/// fence that came too late can pass. Other renderer errors repeat.
pub fn retryable(cause: &Error) -> bool {
    is_lost(cause)
        || matches!(cause.kind(), ErrorKind::OutOfMemory | ErrorKind::TimedOut)
        || stilra_sys::file_limit::exhausted(cause)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_causes_that_can_pass_are_retried() {
        assert!(retryable(&import_error()));
        assert!(retryable(&ErrorKind::OutOfMemory.into()));
        assert!(retryable(&ErrorKind::TimedOut.into()));
        assert!(retryable(&Error::from_raw_os_error(24)));
        assert!(!retryable(&Error::other(
            "invalid surface texture dimensions"
        )));
    }

    #[test]
    fn a_retry_at_once_replaces_the_planned_one_and_counts() {
        let poll = Poll::new().unwrap();
        let retry = Retry {
            count: 1,
            seconds: 0,
        };
        let mut recovery = Recovery::new(retry, "kms", 1);
        recovery.arm(&poll).unwrap();
        assert_eq!(recovery.now(), Some("kms"));
        assert_eq!(poll.wait_timeout(20).unwrap(), None, "the timer stopped");
        assert_eq!(recovery.now(), None, "a device lost again and again ends");
        assert_eq!(Recovery::none().now(), None);
    }

    #[test]
    fn unexpired_retry_timer_is_a_spurious_wakeup_not_an_error() {
        let mut recovery = Recovery {
            retries_left: 1,
            delay_ns: 1,
            timer: Some(Timer::new().unwrap()),
            fallback: false,
            backend: "headless",
        };

        assert!(!recovery.consume_due().unwrap());
        assert!(
            Recovery {
                timer: None,
                ..recovery
            }
            .consume_due()
            .unwrap()
        );
    }
}
