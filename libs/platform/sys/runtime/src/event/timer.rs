//! One-shot monotonic timerfd.
use std::{
    fs::File,
    io::{self, Read},
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd},
};

use super::{O_CLOEXEC, Poll, arming};
use crate::{
    syscall::{O_NONBLOCK, check},
    time::{CLOCK_MONOTONIC, NANOSECONDS_PER_SECOND, Timespec},
};

use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

// linux/timerfd.h creation and settime flags.
const CLOCK_BOOTTIME: i32 = 7;
const TFD_NONBLOCK: i32 = O_NONBLOCK;
const TFD_CLOEXEC: i32 = O_CLOEXEC;
const TFD_RELATIVE: i32 = 0;
const TFD_TIMER_ABSTIME: i32 = 1;

/// Size of the expiration counter a timerfd read returns.
const EXPIRATION_COUNT_SIZE: usize = 8;

/// `struct itimerspec`. A zero `interval` makes the timer one-shot.
#[repr(C)]
#[derive(Default)]
struct TimerSpec {
    interval: Timespec,
    value: Timespec,
}

unsafe extern "C" {
    fn timerfd_create(clock: i32, flags: i32) -> i32;
    fn timerfd_settime(fd: i32, flags: i32, new: *const TimerSpec, old: *mut TimerSpec) -> i32;
}

/// A one-shot CLOCK_MONOTONIC timer; zero disarms it.
///
/// ```no_run
/// use stilra_sys_runtime::event::{Poll, Timer};
///
/// # fn main() -> std::io::Result<()> {
/// let poll = Poll::new()?;
/// let mut timer = Timer::registered(&poll, 1)?;
/// timer.set(1_000_000)?;
/// if poll.wait()? == 1 {
///     timer.consume()?;
/// }
/// # Ok(())
/// # }
/// ```
pub struct Timer(File, AtomicU64);

/// Relative timer that also counts suspend time. Virtual journeys use the
/// harness clock for both timer types.
pub struct SuspendTimer(Timer);

impl SuspendTimer {
    pub fn new() -> io::Result<Self> {
        #[cfg(feature = "test-switches")]
        if crate::vclock::get().is_some() {
            return Timer::new().map(Self);
        }
        Timer::with_clock(CLOCK_BOOTTIME).map(Self)
    }
    #[track_caller]
    pub fn set(&self, ns: u64) -> io::Result<()> {
        self.0.set(ns)
    }
    pub fn consume(&mut self) -> io::Result<()> {
        self.0.consume()
    }
}

impl AsFd for SuspendTimer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Timer {
    /// Create an unarmed timer and register its expiry with the poll.
    pub fn registered(poll: &Poll, token: u64) -> io::Result<Self> {
        let timer = Self::new()?;
        timer.watch(poll, token)?;

        Ok(timer)
    }

    /// Report this timer's expirations as `token`.
    pub fn watch(&self, poll: &Poll, token: u64) -> io::Result<()> {
        self.1.store(token, Relaxed);
        poll.watch(self.as_fd(), token)
    }

    pub fn new() -> io::Result<Self> {
        Self::with_clock(CLOCK_MONOTONIC)
    }

    fn with_clock(clock: i32) -> io::Result<Self> {
        // SAFETY: timerfd_create takes no pointers.
        let fd = check(unsafe { timerfd_create(clock, TFD_NONBLOCK | TFD_CLOEXEC) })?;

        // SAFETY: a successful timerfd_create returns a fresh descriptor
        // nothing else owns.
        Ok(Self(unsafe { File::from_raw_fd(fd) }, AtomicU64::new(0)))
    }

    /// Blocks for `duration` on a fresh timer, so a journey's virtual clock can skip it.
    /// Real time still ends the wait after `duration`.
    #[track_caller]
    pub fn sleep(duration: std::time::Duration) -> io::Result<()> {
        let timer = Self::new()?;
        timer.set(u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX))?;
        super::wait_readable(timer.as_fd(), duration)?;
        Ok(())
    }

    /// Expire `ns` nanoseconds from now.
    #[track_caller]
    pub fn set(&self, ns: u64) -> io::Result<()> {
        arming::record(Location::caller(), ns, self.1.load(Relaxed));

        #[cfg(feature = "test-switches")]
        if let Some(clock) = crate::vclock::get() {
            let deadline = if ns == 0 {
                0
            } else {
                crate::time::monotonic_ns() + ns
            };
            return clock.arm(self.0.as_raw_fd(), deadline, rearm, || {
                if clock.frozen_base().is_some() {
                    self.set_time(clock.real_deadline(deadline), TFD_TIMER_ABSTIME)
                } else {
                    self.set_time(ns, TFD_RELATIVE)
                }
            });
        }

        self.set_time(ns, TFD_RELATIVE)
    }

    /// Expire at the CLOCK_MONOTONIC deadline `ns`.
    #[track_caller]
    pub fn set_at(&self, ns: u64) -> io::Result<()> {
        arming::record(
            Location::caller(),
            ns.saturating_sub(crate::time::monotonic_ns()),
            self.1.load(Relaxed),
        );

        // The timerfd runs on the real clock: arm it where the virtual deadline falls now.
        #[cfg(feature = "test-switches")]
        if let Some(clock) = crate::vclock::get() {
            return clock.arm(self.0.as_raw_fd(), ns, rearm, || {
                self.set_time(
                    if ns == 0 { 0 } else { clock.real_deadline(ns) },
                    TFD_TIMER_ABSTIME,
                )
            });
        }

        self.set_time(ns, TFD_TIMER_ABSTIME)
    }

    fn set_time(&self, ns: u64, flags: i32) -> io::Result<()> {
        let spec = TimerSpec {
            interval: Timespec::default(),
            value: Timespec {
                seconds: (ns / NANOSECONDS_PER_SECOND) as i64,
                nanoseconds: (ns % NANOSECONDS_PER_SECOND) as i64,
            },
        };

        // SAFETY: the timer descriptor is live, `spec` is an initialized
        // itimerspec the kernel only reads, and no old value is requested.
        check(unsafe { timerfd_settime(self.0.as_raw_fd(), flags, &spec, std::ptr::null_mut()) })?;

        Ok(())
    }

    /// Drain the expiration count so the descriptor stops being readable.
    pub fn consume(&mut self) -> io::Result<()> {
        self.consume_shared()
    }

    /// Drain the expiration a poll reported. `false` when there is none any more: serving
    /// one event of a batch can re-arm or stop a timer whose own event still waits in it.
    ///
    /// ```no_run
    /// # use stilra_sys_runtime::event::Timer;
    /// # fn serve(timer: &Timer) -> std::io::Result<()> {
    /// if !timer.expired()? {
    ///     return Ok(());
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn expired(&self) -> io::Result<bool> {
        match self.consume_shared() {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
            Err(error) => Err(error),
        }
    }

    /// Drain an expiration when the timer is shared with a reset handle.
    pub fn consume_shared(&self) -> io::Result<()> {
        match (&self.0).read_exact(&mut [0; EXPIRATION_COUNT_SIZE]) {
            Ok(()) => {}
            // A virtual-clock skip re-arms the timerfd, which discards a pending expiration
            // that a poll wakeup already announced. Journey runs only (a clock is
            // installed); elsewhere callers still see `WouldBlock` for spurious wakeups.
            #[cfg(feature = "test-switches")]
            Err(error)
                if error.kind() == io::ErrorKind::WouldBlock && crate::vclock::get().is_some() => {}
            Err(error) => return Err(error),
        }

        // An expired one-shot timer has no deadline left for the virtual clock to skip to.
        #[cfg(feature = "test-switches")]
        if let Some(clock) = crate::vclock::get() {
            clock.expired(self.0.as_raw_fd());
        }

        Ok(())
    }
}

#[cfg(feature = "test-switches")]
impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(clock) = crate::vclock::get() {
            let _ = clock.arm(self.0.as_raw_fd(), 0, rearm, || Ok(()));
        }
    }
}

/// Re-arm timerfd `fd` at the real CLOCK_MONOTONIC deadline `real_ns` after a virtual skip.
#[cfg(feature = "test-switches")]
fn rearm(fd: i32, real_ns: u64) {
    let spec = TimerSpec {
        interval: Timespec::default(),
        value: Timespec {
            seconds: (real_ns / NANOSECONDS_PER_SECOND) as i64,
            nanoseconds: (real_ns % NANOSECONDS_PER_SECOND) as i64,
        },
    };

    // SAFETY: `fd` is a live timerfd registered by its Timer, which forgets it before
    // closing; `spec` is initialized and only read.
    unsafe { timerfd_settime(fd, TFD_TIMER_ABSTIME, &spec, std::ptr::null_mut()) };
}

impl AsFd for Timer {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

#[test]
fn suspend_timer_consumes_once_and_rearms() {
    let mut timer = SuspendTimer::new().unwrap();
    let poll = Poll::new().unwrap();
    poll.watch(timer.as_fd(), 1).unwrap();
    for _ in 0..2 {
        timer.set(60_000_000_000).unwrap();
        assert_eq!(poll.try_wait().unwrap(), None);
        timer.set(1).unwrap();
        assert_eq!(poll.next(1000).unwrap(), Some(1));
        timer.consume().unwrap();
        assert_eq!(poll.try_wait().unwrap(), None);
    }
}
