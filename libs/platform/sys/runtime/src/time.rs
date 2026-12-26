//! Monotonic clock reads.
use std::ffi::c_long;

/// `CLOCK_MONOTONIC` from linux/time.h.
pub const CLOCK_MONOTONIC: i32 = 1;

pub(crate) const NANOSECONDS_PER_SECOND: u64 = 1_000_000_000;

/// `struct timespec` on LP64 Linux.
#[repr(C)]
#[derive(Default, Copy, Clone)]
pub(crate) struct Timespec {
    pub(crate) seconds: c_long,
    pub(crate) nanoseconds: c_long,
}

unsafe extern "C" {
    fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
}

/// Nanoseconds since an arbitrary fixed point, never decreasing.
pub fn monotonic_ns() -> u64 {
    let real = real_monotonic_ns();

    // Journey builds only: a session under the harness's virtual clock reads skipped time too.
    #[cfg(feature = "test-switches")]
    if let Some(clock) = crate::vclock::get() {
        return clock.virtual_ns(real);
    }

    real
}

/// CLOCK_MONOTONIC itself, without virtual time.
pub(crate) fn real_monotonic_ns() -> u64 {
    let mut time = Timespec::default();

    // SAFETY: CLOCK_MONOTONIC is a valid clock id and `time` is writable,
    // aligned storage for one `struct timespec`.
    assert_eq!(unsafe { clock_gettime(CLOCK_MONOTONIC, &mut time) }, 0);

    time.seconds as u64 * NANOSECONDS_PER_SECOND + time.nanoseconds as u64
}

/// `Instant::now()`, plus the time a journey build's virtual clock has skipped; exactly
/// `Instant::now()` in product builds. Use it where a deadline must follow that clock.
pub fn instant() -> std::time::Instant {
    let now = std::time::Instant::now();

    #[cfg(feature = "test-switches")]
    if let Some(clock) = crate::vclock::get() {
        let mut time = Timespec::default();

        // SAFETY: as in `monotonic_ns`.
        assert_eq!(unsafe { clock_gettime(CLOCK_MONOTONIC, &mut time) }, 0);
        let real = time.seconds as u64 * NANOSECONDS_PER_SECOND + time.nanoseconds as u64;

        let virtual_ns = clock.virtual_ns(real);

        // A frozen clock falls behind real time: step back rather than clamp to real time.
        return match virtual_ns.checked_sub(real) {
            Some(ahead) => now + std::time::Duration::from_nanos(ahead),
            None => now
                .checked_sub(std::time::Duration::from_nanos(real - virtual_ns))
                .unwrap_or(now),
        };
    }

    now
}

/// CPU time the calling thread has consumed, in nanoseconds.
pub fn thread_cpu_ns() -> u64 {
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;
    cpu_clock_ns(CLOCK_THREAD_CPUTIME_ID)
}

/// CPU time all threads of the calling process have consumed, in nanoseconds.
pub fn process_cpu_ns() -> u64 {
    const CLOCK_PROCESS_CPUTIME_ID: i32 = 2;
    cpu_clock_ns(CLOCK_PROCESS_CPUTIME_ID)
}

fn cpu_clock_ns(clock: i32) -> u64 {
    let mut time = Timespec::default();

    // SAFETY: time is writable storage for the kernel's timespec.
    if unsafe { clock_gettime(clock, &mut time) } != 0 {
        return 0;
    }

    time.seconds as u64 * 1_000_000_000 + time.nanoseconds as u64
}
