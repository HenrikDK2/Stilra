use super::{O_NONBLOCK, populated};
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
    pool.set_len(4 * page()).unwrap();

    // Sized but never written: pinning it would allocate every page here.
    assert!(populated(pool.as_fd(), 0, 4 * page()).is_err());

    pool.write_all_at(&vec![1; 3 * page() as usize], 0).unwrap();
    assert!(populated(pool.as_fd(), 0, 3 * page()).is_ok());
    assert!(populated(pool.as_fd(), page(), page()).is_ok());
    assert!(
        populated(pool.as_fd(), 0, 4 * page()).is_err(),
        "last page is a hole"
    );
    assert!(
        populated(pool.as_fd(), 3 * page(), page()).is_err(),
        "starts in a hole"
    );
    assert!(
        populated(pool.as_fd(), 4 * page(), page()).is_err(),
        "past the end"
    );
    assert!(populated(pool.as_fd(), u64::MAX - (page() - 1), page()).is_err());

    // Pages kept past the end of the file do not stand in for a hole inside it.
    // SAFETY: integer arguments on a live descriptor.
    let kept = unsafe {
        fallocate(
            pool.as_raw_fd(),
            FALLOC_FL_KEEP_SIZE,
            4 * page() as i64,
            8 * page() as i64,
        )
    };
    assert_eq!(kept, 0);
    assert!(populated(pool.as_fd(), 0, 4 * page()).is_err());

    // A hole punched later is seen on the next import.
    let punch = FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE;
    assert_eq!(
        // SAFETY: as above.
        unsafe { fallocate(pool.as_raw_fd(), punch, page() as i64, page() as i64) },
        0
    );
    assert!(populated(pool.as_fd(), 0, 3 * page()).is_err());
    assert!(populated(pool.as_fd(), 0, page()).is_ok());

    // The search does not move the offset the client shares with this descriptor.
    pool.seek(SeekFrom::Start(123)).unwrap();
    assert!(populated(pool.as_fd(), 0, page()).is_ok());
    assert_eq!(pool.stream_position().unwrap(), 123);
}

#[test]
fn last_partial_page_of_the_file_counts() {
    // Stilra's and Gecko's pools are exactly `stride * height` bytes long.
    let len = 3 * page() + 100;
    let pool = anonymous_file().unwrap();
    pool.set_len(len).unwrap();
    pool.write_all_at(&vec![1; len as usize], 0).unwrap();

    assert!(populated(pool.as_fd(), 0, 4 * page()).is_ok());
    assert!(populated(pool.as_fd(), 3 * page(), page()).is_ok());
    assert!(
        populated(pool.as_fd(), 0, 5 * page()).is_err(),
        "a whole page past the end"
    );
}

#[test]
fn reserved_pages_exist() {
    let pool = anonymous_file().unwrap();
    pool.set_len(4 * page()).unwrap();
    let error = populated(pool.as_fd(), 0, 4 * page()).unwrap_err();
    assert!(super::unwritten(&error), "{error}");

    // posix_fallocate reserves pages that SEEK_DATA still calls holes.
    assert_eq!(
        // SAFETY: integer arguments on a live descriptor.
        unsafe { fallocate(pool.as_raw_fd(), 0, 0, 4 * page() as i64) },
        0
    );

    if super::existing_pages(pool.as_raw_fd(), 0, page()).is_none() {
        eprintln!("skipped: no cachestat here");
        return;
    }

    assert!(populated(pool.as_fd(), 0, 4 * page()).is_ok());
    assert!(populated(pool.as_fd(), page(), 3 * page() - 100).is_ok());
}

#[test]
fn files_that_are_not_shmem_are_refused() {
    let file = std::fs::File::open("/proc/self/exe").unwrap();
    assert!(populated(file.as_fd(), 0, page()).is_err());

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
        .custom_flags(O_NONBLOCK)
        .open(&path)
        .unwrap();
    let result = populated(fifo.as_fd(), 0, page());
    let _ = std::fs::remove_file(&path);
    assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
}

fn page() -> u64 {
    stilra_sys::memory::page_size() as u64
}

#[test]
fn missing_seek_data_is_retryable() {
    let pool = anonymous_file().unwrap();
    pool.set_len(page()).unwrap();
    let check = || super::seek_populated(pool.as_fd(), 0, page() as i64, page());
    assert!(super::unwritten(&check().unwrap_err()));
    pool.write_all_at(&[1], 0).unwrap();
    check().unwrap();
}
