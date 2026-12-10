//! Whether pinning a pool range would make the compositor allocate memory.
//!
//! `UDMABUF_CREATE` fills holes of the range with new pages, charged to the caller
//! and unswappable while pinned, and takes whole huge pages from a hugetlb file. A
//! range is wrapped only when its pool is plain shmem and every page of it exists
//! already, so the client paid for what gets pinned. A client that punches a hole
//! between this check and the ioctl gains pages the caller's byte caps still count.
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, BorrowedFd};

// linux/magic.h.
const TMPFS_MAGIC: i64 = 0x0102_1994;
// linux/fs.h.
const SEEK_DATA: i32 = 3;
const SEEK_HOLE: i32 = 4;

unsafe extern "C" {
    fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
}

/// Fails unless `pool` is a shmem file whose pages `[start, start + len)` all exist.
/// The client's file offset stays untouched: the search runs on a second open of
/// the file, and a pool that cannot be opened again is refused.
pub fn populated(pool: BorrowedFd<'_>, start: u64, len: u64) -> io::Result<()> {
    let refuse = |reason| io::Error::new(io::ErrorKind::InvalidInput, reason);

    if crate::memory::file_system(pool)? != TMPFS_MAGIC {
        return Err(refuse("pool is not a shmem file"));
    }

    let end = start
        .checked_add(len)
        .and_then(|end| i64::try_from(end).ok())
        .ok_or_else(|| refuse("range overflows"))?;
    let start = start as i64;
    let own = File::open(format!("/proc/self/fd/{}", pool.as_raw_fd()))?;
    let seek = |whence| {
        // SAFETY: integer arguments on a live descriptor this function owns.
        let found = unsafe { lseek(own.as_raw_fd(), start, whence) };

        if found < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(found)
        }
    };

    if seek(SEEK_DATA)? != start || seek(SEEK_HOLE)? < end {
        return Err(refuse("range has pages the client never wrote"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::populated;
    use crate::memory::anonymous_file;
    use std::io::{Seek, SeekFrom};
    use std::os::fd::{AsFd, AsRawFd, FromRawFd};
    use std::os::unix::fs::FileExt;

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
}
