//! Declarations, constants and helpers for libc calls shared by several modules.
//!
//! Values follow the Linux x86_64 ABI headers named next to each group.
use std::{ffi::c_void, io};

unsafe extern "C" {
    pub fn ioctl(fd: i32, request: usize, ...) -> i32;
    pub fn fcntl(fd: i32, command: i32, ...) -> i32;
    pub fn mmap(
        address: *mut c_void,
        len: usize,
        protection: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    pub fn munmap(address: *mut c_void, len: usize) -> i32;
    pub fn setsid() -> i32;
}

/// One `struct iovec` for vectored reads and cross-process copies.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct IoVec {
    pub ptr: *mut c_void,
    pub len: usize,
}

impl Default for IoVec {
    fn default() -> Self {
        Self {
            ptr: std::ptr::null_mut(),
            len: 0,
        }
    }
}

/// Map a negative libc return value to the current `errno`.
pub fn check(result: i32) -> io::Result<i32> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

// asm-generic/ioctl.h request encoding.
const IOC_NUMBER_SHIFT: usize = 0;
const IOC_TYPE_SHIFT: usize = 8;
const IOC_SIZE_SHIFT: usize = 16;
const IOC_DIRECTION_SHIFT: usize = 30;
const IOC_NONE: usize = 0;
const IOC_WRITE: usize = 1;
const IOC_READ: usize = 2;

/// `_IOC(direction, kind, number, size)`.
const fn ioc(direction: usize, kind: u8, number: usize, size: usize) -> usize {
    (direction << IOC_DIRECTION_SHIFT)
        | ((kind as usize) << IOC_TYPE_SHIFT)
        | (number << IOC_NUMBER_SHIFT)
        | (size << IOC_SIZE_SHIFT)
}

/// `_IO(kind, number)`: no argument payload.
pub const fn io_none(kind: u8, number: usize) -> usize {
    ioc(IOC_NONE, kind, number, 0)
}

/// `_IOR(kind, number, size)`: the kernel writes `size` bytes to the argument.
pub const fn io_read(kind: u8, number: usize, size: usize) -> usize {
    ioc(IOC_READ, kind, number, size)
}

/// `_IOW(kind, number, size)`: the kernel reads `size` bytes from the argument.
pub const fn io_write(kind: u8, number: usize, size: usize) -> usize {
    ioc(IOC_WRITE, kind, number, size)
}

/// `_IOWR(kind, number, size)`: the kernel reads and writes `size` bytes.
pub const fn io_read_write(kind: u8, number: usize, size: usize) -> usize {
    ioc(IOC_READ | IOC_WRITE, kind, number, size)
}

// asm-generic/fcntl.h commands and flags.
pub const F_SETFD: i32 = 2;
pub const F_GETFL: i32 = 3;
pub const F_SETFL: i32 = 4;
pub const F_ADD_SEALS: i32 = 1033;
pub const O_NONBLOCK: i32 = 0o4000;

// linux/fcntl.h memfd seals.
pub const F_SEAL_SEAL: i32 = 0x01;
pub const F_SEAL_SHRINK: i32 = 0x02;
pub const F_SEAL_GROW: i32 = 0x04;
pub const F_SEAL_WRITE: i32 = 0x08;
pub const F_SEAL_FUTURE_WRITE: i32 = 0x10;

// asm-generic/mman-common.h protections and mapping flags.
pub const PROT_READ: i32 = 0x1;
pub const PROT_WRITE: i32 = 0x2;
pub const MAP_SHARED: i32 = 0x01;
pub const MAP_PRIVATE: i32 = 0x02;
pub const MAP_ANONYMOUS: i32 = 0x20;

/// `MAP_FAILED` as an address.
pub const MAP_FAILED: usize = usize::MAX;

// Spot-check the encoding against request numbers from the kernel headers.
const _: () = {
    // EVIOCGRAB = _IOW('E', 0x90, int).
    assert!(io_write(b'E', 0x90, 4) == 0x4004_4590);
    // DMA_BUF_IOCTL_EXPORT_SYNC_FILE = _IOWR('b', 2, struct dma_buf_export_sync_file).
    assert!(io_read_write(b'b', 2, 8) == 0xc008_6202);
    // DRM_IOCTL_DROP_MASTER = _IO('d', 0x1f).
    assert!(io_none(b'd', 0x1f) == 0x641f);
    // EVIOCGNAME(256) = _IOC(_IOC_READ, 'E', 0x06, 256).
    assert!(io_read(b'E', 0x06, 256) == 0x8100_4506);
};

unsafe extern "C" {
    fn gettid() -> i32;
}

/// Kernel thread ID for a scheduling request, such as an RTKit request.
pub fn thread_id() -> u64 {
    // SAFETY: gettid takes no arguments and returns the calling thread's ID.
    unsafe { gettid() as u64 }
}
