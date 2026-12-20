//! Virtual monotonic clock for journey runs: feature `test-switches`, never in release builds.
//!
//! The harness maps one shared page (path in `STILRA_VCLOCK`) into every Stilra process of a
//! session. Virtual time is CLOCK_MONOTONIC plus `offset`, which only grows: time runs at real
//! speed and the harness controller skips idle stretches by raising `offset` once the whole
//! sandbox is quiescent. Each process publishes its earliest armed timer deadline, so a skip
//! lands exactly on the next deadline; a helper thread, parked on a futex in the page, re-arms
//! this process's timerfds against the new offset so the timers due fire at once.
//!
//! Page layout (native endian): 0 magic u32, 4 generation u32 (futex word), 8 offset u64,
//! 16 harness deadline u64, 24 harness epoch u64 (controller only), 32 shared frozen base
//! u64 (non-zero: every process's virtual now is it plus `offset`), then from 64 one
//! 16-byte slot per process: pid u32, event loops
//! inside a dispatch u32,
//! earliest deadline u64 (0 = none).
//!
//! Feature `virtual-time-control` (wm's `testing` fixture and the journey harness, never in product
//! builds) adds [`control`]: an in-process caller freezes the clock, so only its skips move
//! virtual time, and skips synchronously.
use std::{
    collections::HashMap,
    ffi::{c_long, c_void},
    fs::OpenOptions,
    os::fd::AsRawFd,
    ptr,
    sync::{
        Mutex, Once, OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

use crate::syscall::{mmap, munmap};

#[cfg(feature = "virtual-time-control")]
pub mod control;

pub(crate) const MAGIC: u32 = u32::from_be_bytes(*b"VCLK");
pub(crate) const PAGE_SIZE: usize = 8192;
const GENERATION: usize = 4;
const OFFSET: usize = 8;
const SHARED_FROZEN: usize = 32;
const SLOTS: usize = 64;
const SLOT_SIZE: usize = 16;
const SLOT_COUNT: usize = (PAGE_SIZE - SLOTS) / SLOT_SIZE;
const SYS_FUTEX: c_long = 202;
const FUTEX_WAIT: c_long = 0;
#[cfg(feature = "virtual-time-control")]
const FUTEX_WAKE: c_long = 1;
const PROT_READ_WRITE: i32 = 0x1 | 0x2;
const MAP_SHARED: i32 = 0x01;

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn getpid() -> i32;
}

pub(crate) struct Clock {
    base: *mut u8,
    slot: Option<usize>,
    pid: i32,
    /// Armed timerfds of this process: descriptor -> virtual deadline.
    timers: Mutex<HashMap<i32, u64>>,
    helper: Once,
    /// Frozen virtual base: when non-zero, virtual now is this plus `offset` and real
    /// time no longer moves it.
    #[cfg(feature = "virtual-time-control")]
    frozen: AtomicU64,
    /// The timer re-arm callback, for synchronous skips.
    #[cfg(feature = "virtual-time-control")]
    rearm: OnceLock<fn(i32, u64)>,
}

// SAFETY: the page is only touched through atomics at fixed, aligned offsets.
unsafe impl Send for Clock {}

// SAFETY: as above.
unsafe impl Sync for Clock {}

static CLOCK: OnceLock<Option<Clock>> = OnceLock::new();

/// The session's virtual clock, or `None` when the harness runs in real time.
pub(crate) fn get() -> Option<&'static Clock> {
    CLOCK.get_or_init(Clock::open).as_ref()
}

impl Clock {
    fn open() -> Option<Self> {
        let path = std::env::var_os("STILRA_VCLOCK")?;
        let file = OpenOptions::new().read(true).write(true).open(path).ok()?;
        // SAFETY: the kernel picks the address; the harness sized the file to PAGE_SIZE.
        let base = unsafe {
            mmap(
                ptr::null_mut(),
                PAGE_SIZE,
                PROT_READ_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };

        if base as isize == -1 {
            return None;
        }

        let mut clock = Self {
            base: base.cast(),
            slot: None,
            // SAFETY: getpid has no preconditions.
            pid: unsafe { getpid() },
            timers: Mutex::new(HashMap::new()),
            helper: Once::new(),
            #[cfg(feature = "virtual-time-control")]
            frozen: AtomicU64::new(0),
            #[cfg(feature = "virtual-time-control")]
            rearm: OnceLock::new(),
        };

        if clock.word(0).load(Ordering::Acquire) != MAGIC {
            // SAFETY: `base` is the live mapping created above.
            unsafe { munmap(base, PAGE_SIZE) };
            return None;
        }

        clock.slot = (0..SLOT_COUNT).find(|&index| {
            let pid = clock.word(SLOTS + index * SLOT_SIZE);
            pid.compare_exchange(0, clock.pid as u32, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        });

        Some(clock)
    }

    fn word(&self, offset: usize) -> &AtomicU32 {
        // SAFETY: offsets are 4-aligned and inside the PAGE_SIZE mapping, which lives as
        // long as `self` (never unmapped once opened).
        unsafe { &*self.base.add(offset).cast::<AtomicU32>() }
    }

    fn double(&self, offset: usize) -> &AtomicU64 {
        // SAFETY: as `word`, with 8-aligned offsets.
        unsafe { &*self.base.add(offset).cast::<AtomicU64>() }
    }

    fn offset(&self) -> u64 {
        self.double(OFFSET).load(Ordering::Acquire)
    }

    /// Virtual monotonic nanoseconds for a real CLOCK_MONOTONIC reading.
    pub(crate) fn virtual_ns(&self, real_ns: u64) -> u64 {
        if let Some(base) = self.frozen_base() {
            return base + self.offset();
        }

        real_ns + self.offset()
    }

    /// Real CLOCK_MONOTONIC deadline for virtual `deadline`, at least 1 ns. A frozen clock
    /// arms a due deadline at 1 ns (fires at once) and disarms (0) a future or zero one.
    pub(crate) fn real_deadline(&self, deadline: u64) -> u64 {
        if self.frozen_base().is_some() {
            return u64::from(deadline != 0 && deadline <= crate::time::monotonic_ns());
        }

        deadline.saturating_sub(self.offset()).max(1)
    }

    /// The frozen virtual base: this process's own, else the one shared by the page.
    pub(crate) fn frozen_base(&self) -> Option<u64> {
        #[cfg(feature = "virtual-time-control")]
        if let Some(base) = self.frozen_here() {
            return Some(base);
        }

        let base = self.double(SHARED_FROZEN).load(Ordering::Acquire);

        (base != 0).then_some(base)
    }

    /// The base this process froze its own clock at ([`control::freeze`]).
    #[cfg(feature = "virtual-time-control")]
    fn frozen_here(&self) -> Option<u64> {
        let base = self.frozen.load(Ordering::Acquire);

        (base != 0).then_some(base)
    }

    /// Wakes every helper parked on the futex word at `offset`, in any process.
    #[cfg(feature = "virtual-time-control")]
    fn wake_all(&self, offset: usize) -> std::io::Result<()> {
        // SAFETY: the word is an aligned u32 inside the live shared mapping; FUTEX_WAKE
        // only uses its address as a key and does not touch memory.
        let woken = unsafe {
            syscall(
                SYS_FUTEX,
                ptr::from_ref(self.word(offset)).cast::<c_void>(),
                FUTEX_WAKE,
                i32::MAX,
            )
        };

        if woken < 0 {
            return Err(std::io::Error::last_os_error());
        }

        Ok(())
    }

    /// Remember timer `fd` armed for virtual `deadline` (0 forgets it) and publish the
    /// process's earliest deadline for the controller.
    pub(crate) fn arm<T>(
        &'static self,
        fd: i32,
        deadline: u64,
        rearm: fn(i32, u64),
        apply: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        if self.pid != current_pid() {
            return apply();
        }

        let mut timers = self
            .timers
            .lock()
            .unwrap_or_else(|error| error.into_inner());

        // Take the generation before the syscall and publication. The first skip
        // may precede the helper's first wait. Holding the timer lock prevents
        // a stale disarm from overwriting a concurrent skip's rearm.
        let seen = self.word(GENERATION).load(Ordering::Acquire);
        let result = apply()?;
        if deadline == 0 {
            timers.remove(&fd);
        } else {
            timers.insert(fd, deadline);
        }

        self.publish(&timers);
        #[cfg(feature = "virtual-time-control")]
        let _ = self.rearm.set(rearm);
        self.helper.call_once(|| {
            std::thread::Builder::new()
                .name("vclock".into())
                .spawn(move || self.follow(rearm, seen))
                .expect("spawn the virtual clock helper");
        });
        Ok(result)
    }

    /// Forget timer `fd` after an expiry, unless it was re-armed for a later deadline.
    pub(crate) fn expired(&self, fd: i32) {
        let mut timers = self
            .timers
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let now = crate::time::monotonic_ns();

        if timers.get(&fd).is_some_and(|&deadline| deadline <= now) {
            timers.remove(&fd);
            self.publish(&timers);
        }
    }

    /// An event loop of this process left (`busy`) or re-entered its blocking wait. The
    /// controller skips only while every process's count is zero: a thread blocked inside
    /// a dispatch (a synchronous round trip) is not idle, however quiet it looks.
    pub(crate) fn dispatching(&self, busy: bool) {
        if let Some(slot) = self.slot.filter(|_| self.pid == current_pid()) {
            let count = self.word(SLOTS + slot * SLOT_SIZE + 4);

            if busy {
                count.fetch_add(1, Ordering::AcqRel);
            } else {
                count.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    fn publish(&self, timers: &HashMap<i32, u64>) {
        if let Some(slot) = self.slot {
            let earliest = timers.values().copied().min().unwrap_or(0);
            self.double(SLOTS + slot * SLOT_SIZE + 8)
                .store(earliest, Ordering::Release);
        }
    }

    /// Helper thread: after each skip, re-arm every timer against the new offset.
    fn follow(&self, rearm: fn(i32, u64), mut seen: u32) {
        #[cfg(test)]
        if let Some(gate) = tests::START.get() {
            gate.wait();
        }
        let generation = self.word(GENERATION);

        loop {
            // SAFETY: the futex word lives in the shared mapping for the process lifetime;
            // FUTEX_WAIT only reads it. Errors (EAGAIN, EINTR) just re-check the word.
            unsafe {
                syscall(
                    SYS_FUTEX,
                    ptr::from_ref(generation).cast::<c_void>(),
                    FUTEX_WAIT,
                    seen,
                    ptr::null::<c_void>(),
                )
            };
            let now = generation.load(Ordering::Acquire);

            if now == seen {
                continue;
            }

            seen = now;

            // A frozen clock's skipper re-arms synchronously; re-arming here as well
            // could re-fire a timer it already consumed.
            #[cfg(feature = "virtual-time-control")]
            if self.frozen_here().is_some() {
                continue;
            }

            let timers = self
                .timers
                .lock()
                .unwrap_or_else(|error| error.into_inner());

            for (&fd, &deadline) in timers.iter() {
                rearm(fd, self.real_deadline(deadline));
            }
        }
    }
}

fn current_pid() -> i32 {
    // SAFETY: getpid has no preconditions.
    unsafe { getpid() }
}

#[cfg(test)]
mod tests;
