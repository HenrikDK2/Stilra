//! `FUTEX_WAKE` on a word of a shared file mapping (test builds only).
//!
//! The virtual clock's helper thread parks on a shared (not private) futex in the
//! clock page; shared futexes are keyed by file and offset, so any mapping of the page
//! wakes it. `stilra-sys` exposes no wake for a [`SharedMapping`]
//! (`stilra_sys::shared_mapping`); this is the only `unsafe` in the `wm` crate and
//! belongs there once that crate grows the call.
#![expect(
    unsafe_code,
    reason = "test-only futex wake; stilra-sys has no safe wrapper yet"
)]

use std::{
    ffi::{c_long, c_void},
    fs::File,
    io,
    os::fd::AsRawFd,
    ptr,
};

const SYS_FUTEX: c_long = 202;
const FUTEX_WAKE: c_long = 1;
const PROT_READ_WRITE: i32 = 0x1 | 0x2;
const MAP_SHARED: i32 = 0x01;

unsafe extern "C" {
    fn mmap(addr: *mut c_void, len: usize, prot: i32, flags: i32, fd: i32, off: i64)
    -> *mut c_void;
    fn munmap(addr: *mut c_void, len: usize) -> i32;
    fn syscall(number: c_long, ...) -> c_long;
}

/// One page of `file`, mapped shared, for waking futex words in it.
pub(super) struct Waker {
    base: *mut c_void,
    len: usize,
}

impl Waker {
    pub(super) fn new(file: &File, len: usize) -> io::Result<Self> {
        // SAFETY: the kernel picks the address; `file` is open read-write and at least
        // `len` bytes long (the clock page); the result is checked before use.
        let base = unsafe {
            mmap(
                ptr::null_mut(),
                len,
                PROT_READ_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };

        if base as isize == -1 {
            return Err(io::Error::last_os_error());
        }

        Ok(Self { base, len })
    }

    /// Wakes every waiter on the 4-aligned word at `offset`.
    pub(super) fn wake_all(&self, offset: usize) -> io::Result<()> {
        assert!(
            offset.is_multiple_of(4) && offset + 4 <= self.len,
            "futex word {offset}"
        );

        // SAFETY: `base + offset` is an aligned word inside the live mapping; FUTEX_WAKE
        // only uses the address as a key and does not touch memory.
        let woken = unsafe {
            syscall(
                SYS_FUTEX,
                self.base.cast::<u8>().add(offset).cast::<c_void>(),
                FUTEX_WAKE,
                i32::MAX,
            )
        };

        if woken < 0 {
            return Err(io::Error::last_os_error());
        }

        Ok(())
    }
}

impl Drop for Waker {
    fn drop(&mut self) {
        // SAFETY: `base`/`len` are the mapping created in `new`, unmapped once here.
        unsafe { munmap(self.base, self.len) };
    }
}
