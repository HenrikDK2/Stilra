//! Monotonic clock reads.
use std::ffi::c_long;

/// `CLOCK_MONOTONIC` from linux/time.h.
pub(crate) const CLOCK_MONOTONIC: i32 = 1;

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
    let mut time = Timespec::default();

    // SAFETY: CLOCK_MONOTONIC is a valid clock id and `time` is writable,
    // aligned storage for one `struct timespec`.
    assert_eq!(unsafe { clock_gettime(CLOCK_MONOTONIC, &mut time) }, 0);

    let real = time.seconds as u64 * NANOSECONDS_PER_SECOND + time.nanoseconds as u64;

    // Journey builds only: a session under the harness's virtual clock reads skipped time too.
    #[cfg(feature = "virtual-time")]
    if let Some(clock) = crate::vclock::get() {
        return clock.virtual_ns(real);
    }

    real
}
