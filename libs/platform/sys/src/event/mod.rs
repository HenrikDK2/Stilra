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
pub(crate) use signal::unblock_termination_in_child;
pub use signal::{SignalAction, SignalSet, sigaction};
pub use signal::{SignalEvent, SignalWatch, Signals, spawn_signal_blocked};
pub use signal::{install_fault_handlers, terminating};
pub use timer::Timer;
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

/// An epoll instance. Callers identify each watched descriptor by a token.
pub struct Poll(OwnedFd);

impl AsFd for Poll {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Poll {
    pub fn new() -> io::Result<Self> {
        // SAFETY: epoll_create1 takes no pointers.
        let fd = check(unsafe { epoll_create1(EPOLL_CLOEXEC) })?;

        // SAFETY: a successful epoll_create1 returns a fresh descriptor that
        // nothing else owns.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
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
        let mut event = EpollEvent::default();

        // Journey builds: a blocking wait parks this loop for the harness virtual clock.
        #[cfg(feature = "test-switches")]
        let _park = (timeout_ms != 0).then(vclock_park::Park::new);

        loop {
            // SAFETY: the epoll descriptor is live and `event` is writable
            // storage for the single result that max_events = 1 allows.
            let ready_count = unsafe { epoll_wait(self.0.as_raw_fd(), &mut event, 1, timeout_ms) };

            if ready_count == 1 {
                let token = event.token;
                wakeups::record(Some(token));
                return Ok(Some(token));
            }

            if ready_count == 0 {
                if timeout_ms > 0 {
                    wakeups::record(None);
                }

                return Ok(None);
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
