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
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::fs::OpenOptionsExt;

// linux/magic.h.
const TMPFS_MAGIC: i64 = 0x0102_1994;
const O_NONBLOCK: i32 = 0o4000;
const O_NOCTTY: i32 = 0o400;
// linux/fs.h.
const SEEK_DATA: i32 = 3;
const SEEK_HOLE: i32 = 4;
// asm-generic/unistd.h: the same number on every architecture.
const SYS_CACHESTAT: i64 = 451;
const ENOSYS: i32 = 38;
const PAGE: u64 = 4096;

unsafe extern "C" {
    fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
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

/// Pages of `[start, start + len)` that exist in shmem file `fd`, in memory or in
/// swap; None when the kernel has no `cachestat`.
fn existing_pages(fd: i32, start: u64, len: u64) -> Option<io::Result<u64>> {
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

/// Fails unless `pool` is a shmem file whose pages `[start, start + len)` all exist.
/// The client's file offset stays untouched: the search runs on a second open of
/// the file, and a pool that cannot be opened again is refused.
pub fn populated(pool: BorrowedFd<'_>, start: u64, len: u64) -> io::Result<()> {
    let refuse = |reason| io::Error::new(io::ErrorKind::InvalidInput, reason);

    if stilra_sys::memory::file_system(pool).map_err(|e| tag(e, Step::Populated))? != TMPFS_MAGIC {
        return Err(refuse("pool is not a shmem file"));
    }

    let end = start
        .checked_add(len)
        .and_then(|end| i64::try_from(end).ok())
        .ok_or_else(|| refuse("range overflows"))?;
    let own = OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK | O_NOCTTY)
        .open(format!("/proc/self/fd/{}", pool.as_raw_fd()))
        .map_err(|error| tag(error, Step::Reopen))?;
    let meta = own
        .metadata()
        .map_err(|error| tag(error, Step::Populated))?;
    if !meta.is_file() {
        return Err(refuse("pool is not a regular file"));
    }
    let size = meta.len();

    // Pages kept past the end of the file belong to no buffer. The page holding the
    // last byte does: pools sized `stride * height` rarely end on a page boundary.
    if end as u64 > size.next_multiple_of(PAGE) {
        return Err(missing_pages());
    }

    if let Some(existing) = existing_pages(own.as_raw_fd(), start, len) {
        return if existing.map_err(|error| tag(error, Step::Cachestat))? >= len.div_ceil(PAGE) {
            Ok(())
        } else {
            Err(missing_pages())
        };
    }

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

#[cfg(test)]
mod tests {
    use super::populated;
    use std::io::{Seek, SeekFrom};
    use std::os::fd::{AsFd, AsRawFd, FromRawFd};
    use std::os::unix::fs::FileExt;
    use stilra_sys::memory::anonymous_file;

    const FALLOC_FL_KEEP_SIZE: i32 = 1;
    const FALLOC_FL_PUNCH_HOLE: i32 = 2;
    const MFD_HUGETLB: u32 = 4;

    unsafe extern "C" {
        fn fallocate(fd: i32, mode: i32, offset: i64, len: i64) -> i32;
        fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> i32;
    }

    #[test]
    fn ranges_with_holes_are_refused() {
        let mut pool = anonymous_file().unwrap();
        pool.set_len(4 * 4096).unwrap();

        // Sized but never written: pinning it would allocate every page here.
        assert!(populated(pool.as_fd(), 0, 4 * 4096).is_err());

        pool.write_all_at(&[1; 3 * 4096], 0).unwrap();
        assert!(populated(pool.as_fd(), 0, 3 * 4096).is_ok());
        assert!(populated(pool.as_fd(), 4096, 4096).is_ok());
        assert!(
            populated(pool.as_fd(), 0, 4 * 4096).is_err(),
            "last page is a hole"
        );
        assert!(
            populated(pool.as_fd(), 3 * 4096, 4096).is_err(),
            "starts in a hole"
        );
        assert!(
            populated(pool.as_fd(), 4 * 4096, 4096).is_err(),
            "past the end"
        );
        assert!(populated(pool.as_fd(), u64::MAX - 4095, 4096).is_err());

        // Pages kept past the end of the file do not stand in for a hole inside it.
        // SAFETY: integer arguments on a live descriptor.
        let kept = unsafe { fallocate(pool.as_raw_fd(), FALLOC_FL_KEEP_SIZE, 4 * 4096, 8 * 4096) };
        assert_eq!(kept, 0);
        assert!(populated(pool.as_fd(), 0, 4 * 4096).is_err());

        // A hole punched later is seen on the next import.
        let punch = FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE;
        // SAFETY: as above.
        assert_eq!(unsafe { fallocate(pool.as_raw_fd(), punch, 4096, 4096) }, 0);
        assert!(populated(pool.as_fd(), 0, 3 * 4096).is_err());
        assert!(populated(pool.as_fd(), 0, 4096).is_ok());

        // The search does not move the offset the client shares with this descriptor.
        pool.seek(SeekFrom::Start(123)).unwrap();
        assert!(populated(pool.as_fd(), 0, 4096).is_ok());
        assert_eq!(pool.stream_position().unwrap(), 123);
    }

    #[test]
    fn last_partial_page_of_the_file_counts() {
        // Stilra's and Gecko's pools are exactly `stride * height` bytes long.
        let len = 3 * 4096 + 100;
        let pool = anonymous_file().unwrap();
        pool.set_len(len).unwrap();
        pool.write_all_at(&vec![1; len as usize], 0).unwrap();

        assert!(populated(pool.as_fd(), 0, 4 * 4096).is_ok());
        assert!(populated(pool.as_fd(), 3 * 4096, 4096).is_ok());
        assert!(
            populated(pool.as_fd(), 0, 5 * 4096).is_err(),
            "a whole page past the end"
        );
    }

    #[test]
    fn reserved_pages_exist() {
        let pool = anonymous_file().unwrap();
        pool.set_len(4 * 4096).unwrap();
        let error = populated(pool.as_fd(), 0, 4 * 4096).unwrap_err();
        assert!(super::unwritten(&error), "{error}");

        // posix_fallocate reserves pages that SEEK_DATA still calls holes.
        // SAFETY: integer arguments on a live descriptor.
        assert_eq!(unsafe { fallocate(pool.as_raw_fd(), 0, 0, 4 * 4096) }, 0);

        if super::existing_pages(pool.as_raw_fd(), 0, 4096).is_none() {
            eprintln!("skipped: no cachestat here");
            return;
        }

        assert!(populated(pool.as_fd(), 0, 4 * 4096).is_ok());
        assert!(populated(pool.as_fd(), 4096, 3 * 4096 - 100).is_ok());
    }

    #[test]
    fn files_that_are_not_shmem_are_refused() {
        let file = std::fs::File::open("/proc/self/exe").unwrap();
        assert!(populated(file.as_fd(), 0, 4096).is_err());

        // SAFETY: a NUL-terminated name; the result is checked before use.
        let huge = unsafe { memfd_create(c"huge".as_ptr(), MFD_HUGETLB) };

        if huge < 0 {
            eprintln!("skipped: no hugetlb memfd here");
            return;
        }

        // SAFETY: a descriptor this test just created and owns.
        let huge = unsafe { std::fs::File::from_raw_fd(huge) };
        assert!(populated(huge.as_fd(), 0, 2 << 20).is_err());
    }

    #[test]
    fn tmpfs_fifo_is_refused_without_blocking() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::OpenOptionsExt;

        unsafe extern "C" {
            fn mkfifo(path: *const std::ffi::c_char, mode: u32) -> i32;
        }

        let path = std::path::PathBuf::from(format!(
            "/dev/shm/stilra-fifo-test-{}-{}",
            std::process::id(),
            stilra_sys::time::monotonic_ns()
        ));
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: c_path is NUL-terminated.
        if unsafe { mkfifo(c_path.as_ptr(), 0o600) } != 0 {
            return;
        }
        let fifo = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(super::O_NONBLOCK)
            .open(&path)
            .unwrap();
        let result = populated(fifo.as_fd(), 0, 4096);
        let _ = std::fs::remove_file(&path);
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }
}
