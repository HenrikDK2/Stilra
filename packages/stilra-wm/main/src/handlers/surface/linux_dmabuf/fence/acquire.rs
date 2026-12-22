//! Acquire fences of deferred dma-buf commits.

use super::*;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use stilra_sys::file_limit;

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

/// Opens what a commit waits on. Without a free descriptor the commit gets `now` and applies
/// without its wait, like one whose fence never signals: our own shortage must not end the
/// client. Every pass of the loop holds a spare descriptor back again.
pub(crate) fn wait_or<T>(
    open: impl FnMut() -> io::Result<T>,
    now: impl FnOnce() -> T,
) -> io::Result<T> {
    match file_limit::with_spare(open) {
        Err(error) if file_limit::exhausted(&error) => {
            stilra_log::debug!("client", "commit applies without its fence: {error}");
            Ok(now())
        }
        opened => opened,
    }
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

struct PooledTimer {
    timer: Rc<Timer>,
    armed: bool,
}

thread_local! {
    /// Persistent registered fence timeout timers for the active `Poll::id()`.
    static FENCE_TIMERS: std::cell::RefCell<(u64, Vec<PooledTimer>)> =
        const { std::cell::RefCell::new((0, Vec::new())) };
}

fn prepare_pool(pool: &mut (u64, Vec<PooledTimer>), poll_id: u64) {
    if pool.0 != poll_id {
        pool.0 = poll_id;
        pool.1.clear();
    }
}

/// The timeout of a commit queued now: a timer armed less than `SHARE_WINDOW_NS` ago and not
/// expired is shared; otherwise a persistent registered idle timer is re-armed and reused so
/// deferred DMA-BUF commits avoid `timerfd_create`/`epoll_ctl`/`close` churn.
pub(super) fn fence_timeout(
    poll: &Poll,
    shared: &mut Option<(Weak<Timer>, u64)>,
) -> Option<Rc<Timer>> {
    // opt-switch: owner=lead since=2026-12-17
    let share = stilra_sys::opt!("shared-fence-timer");
    let now = stilra_sys::time::monotonic_ns();
    let poll_id = poll.id();

    if share
        && let Some((timer, armed)) = shared.as_ref()
        && now.saturating_sub(*armed) < SHARE_WINDOW_NS
        && let Some(upgraded_timer) = timer.upgrade()
        && FENCE_TIMERS.with(|cell| {
            let timers_pool = cell.borrow();
            timers_pool.0 == poll_id
                && timers_pool
                    .1
                    .iter()
                    .any(|entry| entry.armed && Rc::ptr_eq(&entry.timer, &upgraded_timer))
        })
        && !sync_file_ready(upgraded_timer.as_fd()).unwrap_or(true)
    {
        stilra_sys::opt_active!("shared-fence-timer");

        return Some(upgraded_timer);
    }

    let reused = FENCE_TIMERS.with(|cell| {
        let mut pool_ref = cell.borrow_mut();
        prepare_pool(&mut pool_ref, poll_id);
        pool_ref
            .1
            .iter_mut()
            .find(|entry| Rc::strong_count(&entry.timer) == 1)
            .and_then(|entry| {
                if sync_file_ready(entry.timer.as_fd()).unwrap_or(false) {
                    let _ = entry.timer.consume_shared();
                }
                entry.timer.set(FENCE_TIMEOUT_NS).ok()?;
                entry.armed = true;
                Some(Rc::clone(&entry.timer))
            })
    });

    let timer = match reused {
        Some(timer) => timer,
        None => {
            let timer = Rc::new(Timer::registered(poll, TOKEN).ok()?);
            timer.set(FENCE_TIMEOUT_NS).ok()?;
            FENCE_TIMERS.with(|cell| {
                let mut pool_ref = cell.borrow_mut();
                prepare_pool(&mut pool_ref, poll_id);
                if pool_ref.1.len() < 4 {
                    pool_ref.1.push(PooledTimer {
                        timer: Rc::clone(&timer),
                        armed: true,
                    });
                }
            });
            timer
        }
    };

    if share {
        *shared = Some((Rc::downgrade(&timer), now));
    }

    Some(timer)
}

impl State {
    /// Drain any persistent fence timer that already expired while no longer held
    /// by a deferred commit. Unexpired timers stay lazily armed so back-to-back
    /// commits avoid per-commit `timerfd_settime` disarm/re-arm churn.
    pub(crate) fn settle_fence_timer(&mut self) {
        let poll_id = self.sync.poll.id();
        let expired = FENCE_TIMERS.with(|cell| {
            let mut pool = cell.borrow_mut();
            if pool.0 != poll_id {
                return false;
            }
            let mut any = false;
            for entry in &mut pool.1 {
                // PERF: lazy disarm (like `StagingIdle`): only drain and clear
                // `armed` once the one-shot timer actually fires with no holders.
                if entry.armed
                    && Rc::strong_count(&entry.timer) == 1
                    && sync_file_ready(entry.timer.as_fd()).unwrap_or(false)
                {
                    let _ = entry.timer.consume_shared();
                    entry.armed = false;
                    any = true;
                }
            }
            any
        });
        if expired {
            self.sync.fence_timer = None;
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::os::fd::AsRawFd;

    #[stilra_unit::test]
    fn persistent_fence_timer_reuses_fd_and_disarms_lazily_on_expiry() {
        let (harness, _client) = crate::testing::PassHarness::new(false);
        let (_display, mut state) = harness.into_parts();
        let first = fence_timeout(&state.sync.poll, &mut state.sync.fence_timer).unwrap();
        let first_fd = first.as_fd().as_raw_fd();
        drop(first);

        // Unexpired timer stays lazily armed to avoid per-commit timerfd_settime churn.
        state.settle_fence_timer();
        assert!(state.sync.fence_timer.is_some());

        // Next commit reuses the exact same registered timerfd without recreating or re-arming it.
        let second = fence_timeout(&state.sync.poll, &mut state.sync.fence_timer).unwrap();
        assert_eq!(second.as_fd().as_raw_fd(), first_fd);
        assert!(!sync_file_ready(second.as_fd()).unwrap());

        // Once the timer fires with no holders, settle_fence_timer drains and disarms it.
        second.set(1).unwrap();
        while !sync_file_ready(second.as_fd()).unwrap() {
            std::thread::yield_now();
        }
        drop(second);

        state.settle_fence_timer();
        assert!(state.sync.fence_timer.is_none());
    }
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

    let watched = wait_or(
        || {
            let fd = export_write_fence(image)?;

            if sync_file_ready(fd.as_fd())? {
                return Ok(None);
            }

            poll.watch(fd.as_fd(), TOKEN)?;
            Ok(Some(fd))
        },
        || None,
    );

    match watched {
        // Kernels without the ioctl keep the old behavior for GPU buffers: the renderer waits.
        Err(_) if image.map.is_none() => Ok(None),
        watched => watched,
    }
}

impl State {
    /// The pending commit's acquire fence is unsignaled (implicit write fence or explicit point).
    pub(super) fn latch_fence_pending(&self, index: usize, acquire: &Acquire) -> bool {
        let pending = |fence: std::os::fd::BorrowedFd<'_>| !sync_file_ready(fence).unwrap_or(true);

        match acquire {
            Acquire::Fence(fence) => pending(fence.as_fd()),
            Acquire::Implicit => self.surfaces[index]
                .staged
                .buffer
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
