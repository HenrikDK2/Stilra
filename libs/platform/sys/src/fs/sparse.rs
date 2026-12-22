//! Which parts of a file hold stored bytes.

use std::{fs::File, io, ops::Range, os::fd::AsRawFd};

const SEEK_DATA: i32 = 3;
const SEEK_HOLE: i32 = 4;
const ENXIO: i32 = 6;

unsafe extern "C" {
    #[link_name = "lseek64"]
    fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
}

/// The next run of stored bytes at or after `offset`. `None` means the rest reads as zeros.
/// Moves the file position. Filesystems without holes report everything as stored.
pub fn next_data(file: &File, offset: u64) -> io::Result<Option<Range<u64>>> {
    match seek(file, offset, SEEK_DATA) {
        Ok(start) => Ok(Some(start..seek(file, start, SEEK_HOLE)?)),
        Err(error) if error.raw_os_error() == Some(ENXIO) => Ok(None),
        Err(error) => Err(error),
    }
}

fn seek(file: &File, offset: u64, whence: i32) -> io::Result<u64> {
    let offset = i64::try_from(offset).map_err(io::Error::other)?;
    // SAFETY: integer arguments on a live descriptor borrowed for this call.
    let found = unsafe { lseek(file.as_raw_fd(), offset, whence) };

    u64::try_from(found).map_err(|_| io::Error::last_os_error())
}
