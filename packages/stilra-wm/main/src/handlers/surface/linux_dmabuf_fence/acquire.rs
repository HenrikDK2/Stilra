//! Acquire fences of deferred dma-buf commits.

use super::*;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};

/// Test switch `WM_TEST_FRAME_PROFILE_DELAY=acquire`: fake-KMS profiles delay the acquire.
pub(super) fn acquire_delay() -> bool {
    stilra_sys::test_var!("WM_TEST_FRAME_PROFILE_DELAY").is_some_and(|v| v == "acquire")
}

// Use a pollable timer for the fake KMS fixture. The real deferred-commit queue
// sees the same readiness transitions as it would with a sync file.
pub(super) fn test_acquire(poll: &Poll) -> io::Result<OwnedFd> {
    let timer = Timer::new()?;
    let fd = timer.as_fd().try_clone_to_owned()?;
    poll.watch(fd.as_fd(), TOKEN)?;
    timer.set(20_000_000)?;

    Ok(fd)
}

/// Once a GPU dma-buf commit passed its fence gate (signaled, dropped or none pending),
/// nothing waits on the buffer's implicit fence again: a write fence a client attaches
/// later is its own corruption, and must not stall the shared queue.
pub(crate) fn gate_passed() -> bool {
    // opt-switch: owner=lead since=2026-12-16
    let passed = stilra_sys::opt!("gpu-implicit-fence") && !NO_EXPORT.load(Ordering::Relaxed);
    if passed {
        stilra_sys::opt_active!("gpu-implicit-fence");
    }
    passed
}

/// The kernel lacks `export_sync_file` (before 6.0): no gate ever observed a fence, so
/// the renderer keeps waiting on the implicit fence itself.
static NO_EXPORT: AtomicBool = AtomicBool::new(false);

/// Test hook: pretends the kernel can (not) export sync files.
#[cfg(feature = "unit-tests")]
pub(super) fn set_export_supported(supported: bool) {
    NO_EXPORT.store(!supported, Ordering::Relaxed);
}

/// Exports the buffer's implicit write fence, remembering whether the kernel can.
pub(super) fn export_write_fence(image: &Image) -> io::Result<OwnedFd> {
    let fence = export_sync_file(image.fd.as_fd(), Access::Read);

    if image.map.is_none() {
        NO_EXPORT.store(fence.is_err(), Ordering::Relaxed);
    }

    fence
}

/// The implicit write fence of a dma-buf, watched by `poll`, or `None`
/// once its rendering finished.
pub(super) fn pending_acquire(
    acquire: Acquire,
    image: Option<&Image>,
    poll: &Poll,
    gpu_reader: bool,
) -> (io::Result<Option<OwnedFd>>, ShownAcquire<OwnedFd>) {
    let waiter = if gpu_reader {
        FenceWaiter::Reader
    } else {
        FenceWaiter::Compositor
    };

    match acquire.wait(waiter, poll) {
        Ok(Some(explicit)) => (Ok(explicit.wait), explicit.shown),
        Ok(None) => (implicit_fence(image, poll), ShownAcquire::Implicit),
        Err(error) => (Err(error), ShownAcquire::Implicit),
    }
}

/// A fence still pending after this long is dropped: the commit applies as if it had none.
const FENCE_TIMEOUT_NS: u64 = 1_000_000_000;

/// Commits queued within this long of an armed timeout share it, so none waits less than
/// `FENCE_TIMEOUT_NS - SHARE_WINDOW_NS`.
const SHARE_WINDOW_NS: u64 = 100_000_000;

/// The timeout of a commit queued now: a timer armed less than `SHARE_WINDOW_NS` ago and not
/// expired is shared (one timerfd, epoll registration and arming per window, not per commit).
pub(super) fn fence_timeout(
    poll: &Poll,
    shared: &mut Option<(Weak<Timer>, u64)>,
) -> Option<Rc<Timer>> {
    // opt-switch: owner=lead since=2026-12-17
    let share = stilra_sys::opt!("shared-fence-timer");
    let now = stilra_sys::time::monotonic_ns();

    if share
        && let Some((timer, armed)) = shared.as_ref()
        && now.saturating_sub(*armed) < SHARE_WINDOW_NS
        && let Some(timer) = timer.upgrade()
        && !sync_file_ready(timer.as_fd()).unwrap_or(true)
    {
        stilra_sys::opt_active!("shared-fence-timer");

        return Some(timer);
    }

    let timer = Rc::new(Timer::registered(poll, TOKEN).ok()?);
    timer.set(FENCE_TIMEOUT_NS).ok()?;

    if share {
        *shared = Some((Rc::downgrade(&timer), now));
    }

    Some(timer)
}

pub(super) fn implicit_fence(
    image: Option<&Image>,
    poll: &stilra_sys::event::Poll,
) -> io::Result<Option<OwnedFd>> {
    // GPU dma-bufs gate the commit on the implicit write fence too.
    // opt-switch: owner=lead since=2026-12-16
    let gpu = stilra_sys::opt!("gpu-implicit-fence");
    let Some(image) = image.filter(|image| gpu || image.map.is_some()) else {
        return Ok(None);
    };
    if gpu && image.map.is_none() {
        stilra_sys::opt_active!("gpu-implicit-fence");
    }

    let fd = match export_write_fence(image) {
        Ok(fd) => fd,
        // Kernels without the ioctl keep the old behavior for GPU buffers: the renderer waits.
        Err(_) if image.map.is_none() => return Ok(None),
        Err(error) => return Err(error),
    };

    if sync_file_ready(fd.as_fd())? {
        return Ok(None);
    }

    poll.watch(fd.as_fd(), TOKEN)?;
    Ok(Some(fd))
}

impl State {
    /// The pending commit's acquire fence is unsignaled (implicit write fence or explicit point).
    pub(super) fn latch_fence_pending(&self, index: usize, acquire: &Acquire) -> bool {
        let pending = |fence: std::os::fd::BorrowedFd<'_>| !sync_file_ready(fence).unwrap_or(true);

        match acquire {
            Acquire::Fence(fence) => pending(fence.as_fd()),
            Acquire::Implicit => self.surfaces[index]
                .pending
                .as_set()
                .and_then(|buffer| buffer.data::<Image>())
                .and_then(|image| export_write_fence(image).ok())
                .is_some_and(|fence| pending(fence.as_fd())),
            Acquire::Signaled | Acquire::Unsubmitted(_) => false,
        }
    }

    /// Fenced commits (each holds a fence and a timer descriptor) queued by `index`'s client.
    pub(super) fn fenced_commits(&self, index: usize) -> usize {
        let Some(client) = self.surfaces[index].obj.client().map(|client| client.id()) else {
            return 0;
        };

        // perf-ok: runs only for a commit that waits on a pending fence.
        self.surfaces
            .iter()
            .filter(|surface| {
                surface
                    .obj
                    .client()
                    .is_some_and(|candidate| candidate.id() == client)
            })
            .flat_map(|surface| surface.dma.queue.iter())
            .filter(|commit| commit.fence.is_some())
            .count()
    }
}

/// `fence`, or a fake pollable one when the test profile delays acquires on the fake KMS
/// clock (`fake` and a pending buffer): the commit then sees a real readiness transition.
pub(super) fn delayed_acquire(
    fence: io::Result<Option<OwnedFd>>,
    fake: bool,
    poll: &Poll,
) -> io::Result<Option<OwnedFd>> {
    match fence {
        Ok(None) if fake && stilra_trace::profile::enabled() && acquire_delay() => {
            test_acquire(poll).map(Some)
        }
        other => other,
    }
}
