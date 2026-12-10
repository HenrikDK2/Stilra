//! Device-lost fallback: the Vulkan renderer is dropped, rebuilt on lavapipe at once
//! (`fallback.rs`) from the surface pixels, and the GPU comes back after a backoff.
use super::{COMPLETE, Renderer, callbacks, options::Selection};
use crate::{state::State, trace::Event};
use std::cell::RefCell;
use std::io::{self, Error, ErrorKind, Result};
use std::os::fd::AsFd;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use stilra_sys::event::{Poll, Timer};

/// Poll token of the retry timer.
pub const RETRY: u64 = COMPLETE + 1;

/// Where a simulated device loss strikes (`WM_TEST_DEVICE_LOST`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Point {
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
        let value = stilra_os::fixture_var("WM_TEST_DEVICE_LOST")?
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
    static SIMULATION: RefCell<Option<Simulation>> = RefCell::new(Simulation::from_env());
}

/// Test builds (`testing`): arms the hook on this thread without the environment;
/// the in-process fixture's compositor runs on the test thread.
#[cfg(feature = "testing")]
pub(crate) fn simulate(point: Point, trigger: PathBuf) {
    SIMULATION.set(Some(Simulation { point, trigger }));
}

/// Fails like `VK_ERROR_DEVICE_LOST` when the test hook is armed for `point`.
pub(crate) fn check(point: Point) -> Result<()> {
    SIMULATION.with_borrow_mut(|armed| {
        let Some(simulation) = armed
            .as_ref()
            .filter(|s| s.point == point && s.trigger.exists())
        else {
            return Ok(());
        };

        let _ = std::fs::remove_file(&simulation.trigger);
        *armed = None;

        Err(Error::new(
            ErrorKind::BrokenPipe,
            "simulated VK_ERROR_DEVICE_LOST",
        ))
    })
}

/// Notify the private device-loss fixture after a renderer transition.
fn notify_fixture(event: &[u8]) -> Result<()> {
    let Some(path) = stilra_os::fixture_var("WM_TEST_DEVICE_LOST_EVENTS") else {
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

impl Selection {
    /// Opens the renderer into `state` and plans its recovery after a loss, if
    /// one opened. `scale` divides the retry delay like every product timeout
    /// (`WM_TEST_TIME_SCALE`).
    pub fn open_into(
        self,
        state: &mut State,
        retry: Retry,
        backend: &str,
        size: (i32, i32),
        scale: u32,
    ) -> Result<()> {
        state.gpu = self.open(backend, size)?;

        state.gpu_recovery = state.gpu.as_ref().map(|_| Recovery {
            retries_left: retry.count,
            delay_ns: u64::from(retry.seconds) * 1_000_000_000 / u64::from(scale),
            timer: None,
            fallback: false,
            backend: if backend == "kms" { "kms" } else { "headless" },
        });
        crate::diagnostics::phase("renderer-open");

        Ok(())
    }
}

/// What it takes to bring the renderer back after a loss.
pub struct Recovery {
    retries_left: u32,
    delay_ns: u64,
    timer: Option<Timer>,
    /// The renderer is the lavapipe fallback of a lost device.
    pub(super) fallback: bool,
    /// Backend the GPU is reopened for (its render node choice).
    backend: &'static str,
}

impl Recovery {
    /// No retry planned (none configured, or the loss would repeat).
    pub(super) fn none() -> Self {
        Self {
            retries_left: 0,
            delay_ns: 0,
            timer: None,
            fallback: false,
            backend: "kms",
        }
    }

    /// Drains the retry timer. `false` for a spurious wakeup (timer not expired).
    fn consume_due(&mut self) -> Result<bool> {
        let Some(timer) = &mut self.timer else {
            return Ok(true);
        };

        match timer.consume() {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn arm(&mut self, poll: &Poll) -> Result<()> {
        if self.retries_left == 0 {
            return Ok(());
        }

        if self.timer.is_none() {
            let timer = Timer::registered(poll, RETRY)?;
            self.timer = Some(timer);
        }

        self.timer.as_ref().unwrap().set(self.delay_ns.max(1))
    }
}

impl State {
    /// Switches to software after `cause` on `gpu`, which this consumes. Surfaces keep
    /// their pixels except texture-only ones (`forget_lazy_pixels`: their clients are
    /// asked to repaint and they show nothing until they do). Sampled dma-bufs are
    /// copied back through the copier (until that lands a surface shows its previous
    /// pixels). A copier
    /// on the lost device fails the same way and re-advertises linear-only
    /// dma-buf feedback (`Copier::lost`). The whole output repaints on the next
    /// compose.
    pub(super) fn gpu_lost(&mut self, mut gpu: Renderer, cause: Error, poll: &Poll) {
        stilra_log::warn!("renderer", "Vulkan device lost: {cause}");
        let lost_gpu = !gpu.lavapipe();
        let lost_fallback = fallback(&self.gpu_recovery);
        self.trace.push(Event::Number("gpu-device-lost", self.seq));

        if let Some(fence) = gpu.pending.take() {
            let _ = poll.unwatch(fence.as_fd());

            if !self.fake_kms_clock {
                self.finish_dma_release();
                callbacks::complete(self, None);

                for surface in &mut self.surfaces {
                    surface.completed_callbacks = 0;
                }
            }
        }

        gpu.imports.restore_pixels(self, false);

        self.forget_lazy_pixels();

        // Teardown with the device lost: every Vulkan object frees here.
        drop(gpu);
        self.drop_gpu_targets();

        self.dirty.add(self.bounds());

        if !retryable(&cause) {
            // A renderer error that is not device loss (an oversized canvas, say) would
            // fail again on reopen: no retry instead of flapping.
            self.gpu_recovery = None;
        }

        if let Some(recovery) = &mut self.gpu_recovery
            && let Err(e) = recovery.arm(poll)
        {
            stilra_log::warn!("app", "gpu: retry timer: {e}");
        }

        self.gpu_fallback(lost_gpu, lost_fallback);
        let _ = notify_fixture(b"gpu-device-lost");
    }

    /// `gpu_lost`, then the frame that was owed, drawn at once on the fallback.
    pub(super) fn gpu_lost_compose(
        &mut self,
        gpu: Renderer,
        cause: Error,
        poll: &Poll,
        measure: bool,
    ) -> Result<()> {
        self.dirty.add(self.bounds());
        self.gpu_lost(gpu, cause, poll);

        self.headless_compose(poll, measure)
    }

    /// Handles a poll wakeup of the renderer: a frame fence or the retry timer.
    pub fn gpu_wake(&mut self, token: u64, poll: &Poll, refresh: u32) -> Result<()> {
        match token {
            RETRY => self.gpu_retry(poll),
            super::STAGING_IDLE => {
                self.gpu_staging_idle(poll);
                Ok(())
            }
            super::CAPTURE => {
                self.gpu_capture_wake(poll);
                Ok(())
            }
            _ => self.gpu_complete(poll, refresh),
        }
    }

    /// Retry timer fired: reopens Vulkan and repaints on it, or backs off again.
    fn gpu_retry(&mut self, poll: &Poll) -> Result<()> {
        let Some(mut recovery) = self.gpu_recovery.take() else {
            return Ok(());
        };

        // Restored whatever happens, or Vulkan would never be retried.
        let result = self.gpu_retry_step(&mut recovery, poll);
        self.gpu_recovery = Some(recovery);

        result
    }

    fn gpu_retry_step(&mut self, recovery: &mut Recovery, poll: &Poll) -> Result<()> {
        if !recovery.consume_due()? {
            return Ok(());
        }

        recovery.retries_left = recovery.retries_left.saturating_sub(1);

        match Selection::open_vulkan(recovery.backend, (self.w, self.h)) {
            Ok(renderer) => {
                stilra_log::info!("app", "gpu: Vulkan restored");
                self.trace.push(Event::Number("gpu-restored", self.seq));
                recovery.fallback = false;
                self.gpu_replace(renderer, poll);
                let _ = notify_fixture(b"gpu-restored");
            }
            Err(e) => {
                stilra_log::warn!("app", "gpu: Vulkan retry failed: {e}");
                recovery.arm(poll)?;
            }
        }

        Ok(())
    }
}

/// Whether composition is software for good: no renderer, and none coming back.
/// While Vulkan may return, surfaces keep their own pixels so the returning
/// renderer can upload them (software defers a first buffer into the output
/// frame instead). Texture-only surfaces lost theirs with the device.
pub(crate) fn absent(gpu: &Option<Renderer>, recovery: &Option<Recovery>) -> bool {
    gpu.is_none() && recovery.as_ref().is_none_or(|r| r.retries_left == 0)
}

/// Whether the renderer is the lavapipe fallback of a lost device.
pub(crate) fn fallback(recovery: &Option<Recovery>) -> bool {
    recovery.as_ref().is_some_and(|r| r.fallback)
}

/// Cause reported when an import found the device lost.
pub(super) fn import_error() -> Error {
    Error::new(ErrorKind::BrokenPipe, "dma-buf import")
}

/// An import that reports a lost device marks the renderer lost; its commit
/// keeps the copier path and the next compose falls back.
pub(super) fn is_lost(error: &io::Error) -> bool {
    error.kind() == ErrorKind::BrokenPipe
}

/// Only a real device loss can heal by reopening Vulkan; other renderer errors repeat.
fn retryable(cause: &Error) -> bool {
    is_lost(cause)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_device_loss_is_retried() {
        assert!(retryable(&import_error()));
        assert!(!retryable(&Error::other(
            "invalid surface texture dimensions"
        )));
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
