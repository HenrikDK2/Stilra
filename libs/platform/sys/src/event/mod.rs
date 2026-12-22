//! Linux x86_64 event descriptors: epoll readiness, signals and timers.
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
};

use crate::syscall::check;

mod arming;
mod dispatch_cpu;
mod interest;
mod readable;
mod signal;
mod timer;
#[cfg(feature = "test-switches")]
mod vclock_park;
mod wakeups;
mod watchdog;

pub use arming::{ArmSite, arm_sites};
pub use dispatch_cpu::{CpuStats, note_work};
pub use readable::wait_readable;
pub use signal::{SignalAction, SignalSet, sigaction};
pub use signal::{SignalEvent, SignalWatch, Signals, spawn_signal_blocked};
pub use signal::{install_fault_handlers, terminating};
pub use signal::{restore_signals_in_child, unblock_termination_in_child};
pub use timer::{SuspendTimer, Timer};
pub use wakeups::{Dispatch, Stamp, long_dispatches};
pub use wakeups::{HANDLER_BUCKETS, WakeupSource, handler_done, handler_start};
pub use wakeups::{name_wakeup, set_wakeup_counting, wakeup_sources};
pub use watchdog::StallWatchdog;

/// `O_CLOEXEC` from asm-generic/fcntl.h. The epoll, eventfd, signalfd and
/// timerfd close-on-exec flags are defined as this value.
const O_CLOEXEC: i32 = 0o2_000_000;
const _: () = assert!(O_CLOEXEC == 0x80000);

// sys/epoll.h creation flag, control operations and readiness flags.
const EPOLL_CLOEXEC: i32 = O_CLOEXEC;
const EPOLL_CTL_ADD: i32 = 1;
const EPOLL_CTL_DEL: i32 = 2;
const EPOLL_CTL_MOD: i32 = 3;
const EPOLLIN: u32 = 0x001;
const EPOLLPRI: u32 = 0x002;
const EPOLLOUT: u32 = 0x004;

/// Timeout that makes `epoll_wait` block until an event arrives.
const WAIT_FOREVER: i32 = -1;

/// `struct epoll_event`, which is packed on x86_64.
///
/// The kernel returns `token` unchanged when the descriptor becomes ready.
#[repr(C, packed)]
#[derive(Default, Copy, Clone)]
struct EpollEvent {
    flags: u32,
    token: u64,
}

unsafe extern "C" {
    fn epoll_create1(flags: i32) -> i32;
    fn epoll_ctl(epoll_fd: i32, operation: i32, fd: i32, event: *mut EpollEvent) -> i32;
    fn epoll_wait(epoll_fd: i32, events: *mut EpollEvent, max_events: i32, timeout_ms: i32) -> i32;
}

/// Maximum events drained per `epoll_wait` syscall.
const MAX_BATCH: usize = 64;

/// Monotonic identifier assigned to each `Poll` instance so caches can distinguish
/// a live `Poll` from a later one that reused the same file descriptor number.
static NEXT_POLL_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// An epoll instance. Callers identify each watched descriptor by a token.
pub struct Poll(OwnedFd, u64);

impl AsFd for Poll {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Poll {
    pub fn new() -> io::Result<Self> {
        // SAFETY: epoll_create1 takes no pointers.
        let fd = check(unsafe { epoll_create1(EPOLL_CLOEXEC) })?;
        let id = NEXT_POLL_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

        // SAFETY: a successful epoll_create1 returns a fresh descriptor that
        // nothing else owns.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }, id))
    }

    /// Unique identifier for this `Poll` instance (never reused within a process).
    #[inline]
    pub fn id(&self) -> u64 {
        self.1
    }

    /// Report `token` whenever `fd` is readable.
    pub fn watch(&self, fd: BorrowedFd, token: u64) -> io::Result<()> {
        let mut event = EpollEvent {
            flags: EPOLLIN,
            token,
        };

        self.control(EPOLL_CTL_ADD, fd, Some(&mut event))
    }

    /// Block until a watched descriptor is ready and return its token.
    pub fn wait(&self) -> io::Result<u64> {
        Ok(self
            .next(WAIT_FOREVER)?
            .expect("infinite epoll wait cannot time out"))
    }

    /// Block until at least one watched descriptor is ready and fill `out` with up to
    /// `out.len().min(64)` ready tokens. Returns the number of tokens written.
    pub fn wait_batch(&self, out: &mut [u64]) -> io::Result<usize> {
        self.next_batch(WAIT_FOREVER, out)
    }

    /// Return a ready token without blocking, or `None` when nothing is ready.
    pub fn try_wait(&self) -> io::Result<Option<u64>> {
        self.next(0)
    }

    /// Block up to `timeout_ms` (at least 1) for one ready token; `None` on timeout.
    /// Test builds only: the in-process fixture waits for a due timer to fire.
    #[cfg(feature = "virtual-time-control")]
    pub fn wait_timeout(&self, timeout_ms: i32) -> io::Result<Option<u64>> {
        self.next(timeout_ms.max(1))
    }

    /// Wait up to `timeout_ms` for one ready token, retrying on `EINTR`.
    /// Returns `None` when the timeout expires first.
    fn next(&self, timeout_ms: i32) -> io::Result<Option<u64>> {
        let mut token = 0;
        let count = self.next_batch(timeout_ms, std::slice::from_mut(&mut token))?;
        Ok((count == 1).then_some(token))
    }

    /// Wait up to `timeout_ms` for ready tokens, retrying on `EINTR`, storing up to
    /// `out.len().min(MAX_BATCH)` tokens in `out` and recording wakeup accounting for each.
    pub(super) fn next_batch(&self, timeout_ms: i32, out: &mut [u64]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }

        let limit = out.len().min(MAX_BATCH);
        let mut events = [EpollEvent::default(); MAX_BATCH];

        // Journey builds: a blocking wait parks this loop for the harness virtual clock.
        #[cfg(feature = "test-switches")]
        let _park = (timeout_ms != 0).then(vclock_park::Park::new);

        loop {
            // SAFETY: the epoll descriptor is live and `events` is writable
            // storage for at least `limit` entries (bounded by MAX_BATCH).
            let ready_count = unsafe {
                epoll_wait(
                    self.0.as_raw_fd(),
                    events.as_mut_ptr(),
                    limit as i32,
                    timeout_ms,
                )
            };

            if ready_count > 0 {
                let count = (ready_count as usize).min(limit);

                for (slot, event) in out[..count].iter_mut().zip(&events[..count]) {
                    let token = event.token;
                    *slot = token;
                    wakeups::record(Some(token));
                }

                return Ok(count);
            }

            if ready_count == 0 {
                if timeout_ms > 0 {
                    wakeups::record(None);
                }

                return Ok(0);
            }

            let error = io::Error::last_os_error();

            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
    }

    /// Run one `epoll_ctl` operation on `fd`. `EPOLL_CTL_DEL` passes no event.
    fn control(
        &self,
        operation: i32,
        fd: BorrowedFd,
        event: Option<&mut EpollEvent>,
    ) -> io::Result<()> {
        let event = event.map_or(std::ptr::null_mut(), std::ptr::from_mut);

        // SAFETY: both descriptors are live for the call, and `event` is
        // either null or points to one initialized epoll_event, which the
        // kernel only reads.
        check(unsafe { epoll_ctl(self.0.as_raw_fd(), operation, fd.as_raw_fd(), event) })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eventfd::EventFd;

    #[test]
    fn wait_batch_drains_multiple_ready_tokens_and_ids_are_unique() {
        let first = Poll::new().unwrap();
        let second = Poll::new().unwrap();
        assert_ne!(first.id(), second.id());

        let ev1 = EventFd::new(0, false).unwrap();
        let ev2 = EventFd::new(0, false).unwrap();
        let ev3 = EventFd::new(0, false).unwrap();
        first.watch(ev1.as_fd(), 11).unwrap();
        first.watch(ev2.as_fd(), 22).unwrap();
        first.watch(ev3.as_fd(), 33).unwrap();
        ev1.signal(1).unwrap();
        ev2.signal(1).unwrap();
        ev3.signal(1).unwrap();

        let mut batch = [0u64; 8];
        let count = first.wait_batch(&mut batch).unwrap();
        assert_eq!(count, 3);
        let mut seen = batch[..count].to_vec();
        seen.sort_unstable();
        assert_eq!(seen, [11, 22, 33]);
    }
}
