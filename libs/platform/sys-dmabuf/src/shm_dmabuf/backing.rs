//! Whether pinning a pool range would make the compositor allocate memory.
//!
//! `UDMABUF_CREATE` fills holes of the range with new pages, charged to the caller
//! and unswappable while pinned, and takes whole huge pages from a hugetlb file. A
//! range is wrapped only when its pool is plain shmem and every page of it exists
//! already, so the client paid for what gets pinned. A client that punches a hole
//! between this check and the ioctl gains pages the caller's byte caps still count.
//!
//! Pages are counted with `cachestat(2)` (Linux 6.5): resident and swapped-out shmem
//! pages exist, and so do pages a client reserved with `posix_fallocate`
//! (libwayland's `os_create_anonymous_file`, GTK) and has not written yet, which
//! `SEEK_DATA` reports as holes. Kernels without `cachestat` use `SEEK_DATA`/`SEEK_HOLE`.
use crate::shm_route::{Step, tag};
use std::fs::OpenOptions;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::fs::OpenOptionsExt;
use stilra_sys::syscall::{F_SEAL_FUTURE_WRITE, F_SEAL_SHRINK, F_SEAL_WRITE, fcntl};

// linux/magic.h.
const TMPFS_MAGIC: i64 = 0x0102_1994;
const F_GET_SEALS: i32 = 1034;
const AT_EMPTY_PATH: i32 = 0x1000;
const STATX_TYPE: u32 = 1;
const STATX_SIZE: u32 = 0x200;
const S_IFMT: u16 = 0o170000;
const S_IFREG: u16 = 0o100000;
const O_NONBLOCK: i32 = 0o4000;
const O_NOCTTY: i32 = 0o400;
// linux/fs.h.
const SEEK_DATA: i32 = 3;
const SEEK_HOLE: i32 = 4;
// asm-generic/unistd.h: the same number on every architecture.
const SYS_CACHESTAT: i64 = 451;
const ENOSYS: i32 = 38;
const PAGE: u64 = 4096;

#[repr(C)]
struct RawStatx {
    mask: u32,
    block_size: u32,
    attributes: u64,
    links: u32,
    uid: u32,
    gid: u32,
    mode: u16,
    spare: u16,
    inode: u64,
    size: u64,
    blocks: u64,
    attributes_mask: u64,
    times: [u64; 8],
    rest: [u64; 16],
}

unsafe extern "C" {
    fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
    fn statx(
        dir: i32,
        name: *const std::ffi::c_char,
        flags: i32,
        mask: u32,
        out: *mut RawStatx,
    ) -> i32;
    fn syscall(number: i64, ...) -> i64;
}

/// Error of a range with pages the client never wrote nor reserved. The range can
/// qualify later, once the client has drawn into it.
#[derive(Debug)]
pub struct Unwritten;

impl std::fmt::Display for Unwritten {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("range has pages the client never wrote")
    }
}

impl std::error::Error for Unwritten {}

/// Whether `error` is [`populated`] refusing a range with missing pages.
pub fn unwritten(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|inner| inner.is::<Unwritten>())
}

/// Error of a pool that cannot be wrapped as a udmabuf (not shmem, not regular,
/// missing `F_SEAL_SHRINK`, or write-sealed). Every buffer on the pool fails alike.
#[derive(Debug)]
pub struct Ineligible(&'static str, Step);

impl std::fmt::Display for Ineligible {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for Ineligible {}

/// Whether `error` rejected the whole pool rather than one buffer range or hole.
pub fn ineligible(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<Ineligible>())
}

/// The check that rejected the whole pool, if one did ([`ineligible`]).
pub fn ineligible_step(error: &io::Error) -> Option<Step> {
    let inner = error.get_ref()?.downcast_ref::<Ineligible>()?;

    Some(inner.1)
}

fn ineligible_error(reason: &'static str, step: Step) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, Ineligible(reason, step))
}

#[repr(C)]
struct CachestatRange {
    off: u64,
    len: u64,
}

#[repr(C)]
#[derive(Default)]
struct Cachestat {
    nr_cache: u64,
    nr_dirty: u64,
    nr_writeback: u64,
    nr_evicted: u64,
    nr_recently_evicted: u64,
}

/// Stats `pool` directly via `statx(AT_EMPTY_PATH)` without reopening `/proc/self/fd`.
fn file_stat(pool: BorrowedFd<'_>) -> io::Result<(u16, u64)> {
    let mut out = MaybeUninit::<RawStatx>::zeroed();
    // SAFETY: empty NUL-terminated path, live descriptor, writable `struct statx`.
    if unsafe {
        statx(
            pool.as_raw_fd(),
            c"".as_ptr(),
            AT_EMPTY_PATH,
            STATX_TYPE | STATX_SIZE,
            out.as_mut_ptr(),
        )
    } != 0
    {
        return Err(tag(io::Error::last_os_error(), Step::Populated));
    }

    // SAFETY: kernel filled the struct; all fields accept any bit pattern.
    let out = unsafe { out.assume_init() };
    Ok((out.mode, out.size))
}

/// Pages of `[start, start + len)` that exist in shmem file `fd`, in memory or in
/// swap; None when the kernel has no `cachestat`.
pub(super) fn existing_pages(fd: i32, start: u64, len: u64) -> Option<io::Result<u64>> {
    let range = CachestatRange { off: start, len };
    let mut counts = Cachestat::default();
    // SAFETY: both pointers name live structs laid out as the kernel's for this call.
    let done = unsafe { syscall(SYS_CACHESTAT, fd, &raw const range, &raw mut counts, 0u32) };

    if done != 0 {
        let error = io::Error::last_os_error();

        return (error.raw_os_error() != Some(ENOSYS)).then_some(Err(error));
    }

    // Swapped-out shmem pages count as evicted.
    Some(Ok(counts.nr_cache + counts.nr_evicted))
}

fn missing_pages() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, Unwritten)
}

/// Checks pool-wide udmabuf requirements (regular shmem file, `F_SEAL_SHRINK` set,
/// `F_SEAL_WRITE` absent) and returns the pool's current byte length.
pub fn check_pool(pool: BorrowedFd<'_>) -> io::Result<u64> {
    if stilra_sys::memory::file_system(pool).map_err(|error| tag(error, Step::Populated))?
        != TMPFS_MAGIC
    {
        return Err(ineligible_error("pool is not a shmem file", Step::PoolKind));
    }

    let (mode, size) = file_stat(pool)?;
    if mode & S_IFMT != S_IFREG {
        return Err(ineligible_error(
            "pool is not a regular file",
            Step::PoolKind,
        ));
    }

    // SAFETY: F_GET_SEALS takes a live descriptor and no pointer arguments.
    let seals = unsafe { fcntl(pool.as_raw_fd(), F_GET_SEALS) };
    if seals < 0 || seals & F_SEAL_SHRINK == 0 {
        return Err(ineligible_error(
            "pool lacks F_SEAL_SHRINK",
            Step::ShrinkSeal,
        ));
    }
    if seals & (F_SEAL_WRITE | F_SEAL_FUTURE_WRITE) != 0 {
        return Err(ineligible_error("pool is write-sealed", Step::WriteSeal));
    }

    Ok(size)
}

/// Checks that pages `[start, start + len)` exist in shmem `pool` of known byte `size`.
/// Uses `cachestat(2)` directly on `pool`; reopens `/proc/self/fd` only on `ENOSYS` fallback.
pub(super) fn populated_with_size(
    pool: BorrowedFd<'_>,
    start: u64,
    len: u64,
    size: u64,
) -> io::Result<()> {
    let end = start
        .checked_add(len)
        .and_then(|end| i64::try_from(end).ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "range overflows"))?;

    // Pages kept past the end of the file belong to no buffer. The page holding the
    // last byte does: pools sized `stride * height` rarely end on a page boundary.
    if end as u64 > size.next_multiple_of(PAGE) {
        return Err(missing_pages());
    }

    if let Some(existing) = existing_pages(pool.as_raw_fd(), start, len) {
        return if existing.map_err(|error| tag(error, Step::Cachestat))? >= len.div_ceil(PAGE) {
            Ok(())
        } else {
            Err(missing_pages())
        };
    }

    let own = OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK | O_NOCTTY)
        .open(format!("/proc/self/fd/{}", pool.as_raw_fd()))
        .map_err(|error| tag(error, Step::Reopen))?;
    let start = start as i64;
    let seek = |whence| {
        // SAFETY: integer arguments on a live descriptor this function owns.
        let found = unsafe { lseek(own.as_raw_fd(), start, whence) };

        if found < 0 {
            Err(tag(io::Error::last_os_error(), Step::Populated))
        } else {
            Ok(found)
        }
    };

    // SEEK_HOLE finds the end of the file, not of its last page.
    if seek(SEEK_DATA)? != start || seek(SEEK_HOLE)? < end.min(size as i64) {
        return Err(missing_pages());
    }

    Ok(())
}

/// Fails unless `pool` is a shmem file whose pages `[start, start + len)` all exist.
/// The client's file offset stays untouched.
pub fn populated(pool: BorrowedFd<'_>, start: u64, len: u64) -> io::Result<()> {
    if stilra_sys::memory::file_system(pool).map_err(|error| tag(error, Step::Populated))?
        != TMPFS_MAGIC
    {
        return Err(ineligible_error("pool is not a shmem file", Step::PoolKind));
    }

    let (mode, size) = file_stat(pool)?;
    if mode & S_IFMT != S_IFREG {
        return Err(ineligible_error(
            "pool is not a regular file",
            Step::PoolKind,
        ));
    }

    populated_with_size(pool, start, len, size)
}

#[cfg(test)]
#[path = "backing_tests.rs"]
mod tests;
