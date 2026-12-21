use super::check;
use std::{
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd},
    path::Path,
};

unsafe extern "C" {
    fn syncfs(fd: i32) -> i32;
}

/// Filesystems whose `syncfs` also empties the drive's own write cache: ext4, XFS, Btrfs and
/// F2FS. Others, such as FAT and exFAT, need `fsync` on a file for that.
const FLUSHES_DRIVE: [i64; 4] = [0xef53, 0x5846_5342, 0x9123_683e, 0xf2f5_2010];

/// Makes everything written to one filesystem durable at once, instead of file by file.
///
/// Open it before writing: Linux reports only the write errors that follow.
///
/// ```no_run
/// use stilra_sys::fs::FilesystemFlush;
/// if let Some(flush) = FilesystemFlush::open("/mnt/backup".as_ref())? {
///     std::fs::write("/mnt/backup/file", b"content")?;
///     flush.flush()?;
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct FilesystemFlush(File);

impl FilesystemFlush {
    /// None when this filesystem must be flushed file by file instead.
    pub fn open(directory: &Path) -> io::Result<Option<Self>> {
        let directory = super::open_directory(directory)?;
        let kind = crate::memory::file_system(directory.as_fd())?;

        Ok(FLUSHES_DRIVE.contains(&kind).then_some(Self(directory)))
    }

    pub fn flush(&self) -> io::Result<()> {
        // SAFETY: The descriptor stays open for the duration of the call.
        check(unsafe { syncfs(self.0.as_raw_fd()) }).map(drop)
    }
}

#[test]
fn only_filesystems_that_empty_the_drive_cache_are_flushed_at_once() {
    // The kernel's own process filesystem stores nothing on a drive.
    assert!(FilesystemFlush::open("/proc".as_ref()).unwrap().is_none());
    assert!(FilesystemFlush::open("/dev/null".as_ref()).is_err());

    let directory = std::env::temp_dir();
    if let Some(flush) = FilesystemFlush::open(&directory).unwrap() {
        flush.flush().unwrap();
    }
}
