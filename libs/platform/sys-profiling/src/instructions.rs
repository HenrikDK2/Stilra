//! User-space instruction count of this process, for per-phase startup cost.

use std::ffi::{c_long, c_void};
use std::os::fd::RawFd;
use std::sync::OnceLock;

const SYS_PERF_EVENT_OPEN: c_long = 298;
const PERF_FLAG_FD_CLOEXEC: c_long = 8;
/// `perf_event_attr.type` 0 (hardware), `.config` 1 (instructions).
const HARDWARE_INSTRUCTIONS: u64 = 1;
/// `inherit` (threads started later count too), `exclude_kernel`, `exclude_hv`.
const FLAGS: u64 = (1 << 1) | (1 << 5) | (1 << 6);

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn read(fd: i32, buffer: *mut c_void, count: usize) -> isize;
}

fn open() -> Option<RawFd> {
    let mut attr = [0u64; 16];

    attr[0] = 128 << 32;
    attr[1] = HARDWARE_INSTRUCTIONS;
    attr[5] = FLAGS;

    // SAFETY: `attr` is a valid, zero-padded 128-byte perf_event_attr that outlives the call.
    let fd = unsafe {
        syscall(
            SYS_PERF_EVENT_OPEN,
            attr.as_ptr(),
            0 as c_long,
            -1 as c_long,
            -1 as c_long,
            PERF_FLAG_FD_CLOEXEC,
        )
    };

    (fd >= 0).then_some(fd as RawFd)
}

/// User instructions retired by this process (all threads) since the first call, or `None`
/// where the kernel or hardware does not allow counting. The first call starts the counter.
pub fn user_instructions() -> Option<u64> {
    static FD: OnceLock<Option<RawFd>> = OnceLock::new();

    let fd = (*FD.get_or_init(open))?;
    let mut count = [0u8; 8];

    // SAFETY: reads at most eight bytes into a live buffer of that size.
    let read = unsafe { read(fd, count.as_mut_ptr().cast(), count.len()) };

    (read == 8).then(|| u64::from_ne_bytes(count))
}
