use std::ffi::c_long;

#[repr(C)]
#[derive(Default)]
struct Timespec {
    sec: c_long,
    nsec: c_long,
}

unsafe extern "C" {
    fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
}

pub fn monotonic_ns() -> u64 {
    let mut ts = Timespec::default();
    // SAFETY: Linux CLOCK_MONOTONIC is 1 and ts is writable, aligned C storage.
    assert_eq!(unsafe { clock_gettime(1, &mut ts) }, 0);
    ts.sec as u64 * 1_000_000_000 + ts.nsec as u64
}
