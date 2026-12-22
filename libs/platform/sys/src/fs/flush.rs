use super::check;
use std::{
    fs::File,
    io,
    ops::Range,
    os::fd::{AsFd, AsRawFd},
    path::Path,
};

unsafe extern "C" {
    fn syncfs(fd: i32) -> i32;
    #[link_name = "sync_file_range"]
    fn raw_sync_range(fd: i32, offset: i64, count: i64, flags: u32) -> i32;
}

const WAIT_BEFORE: u32 = 1;
const WRITE: u32 = 2;

/// Filesystems whose `syncfs` also empties the drive's own write cache: ext4, XFS, Btrfs and
/// F2FS. Others, such as FAT and exFAT, need `fsync` on a file for that. The last one, tmpfs,
/// has no drive: flushing a file there does nothing either.
const FLUSHES_DRIVE: [i64; 5] = [0xef53, 0x5846_5342, 0x9123_683e, 0xf2f5_2010, 0x0102_1994];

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

/// Ask Linux to start writing part of a file to its drive. This alone makes nothing durable.
pub fn start_writeback(file: &File, range: Range<u64>) -> io::Result<()> {
    sync_range(file, range, WRITE)
}

/// Wait until started writes in part of a file finish. Linux reports a failed write once per
/// open file, so an error here means the file is damaged even if a later flush succeeds.
pub fn await_writeback(file: &File, range: Range<u64>) -> io::Result<()> {
    sync_range(file, range, WAIT_BEFORE)
}

fn sync_range(file: &File, range: Range<u64>, flags: u32) -> io::Result<()> {
    let offset = i64::try_from(range.start).map_err(io::Error::other)?;
    let end = i64::try_from(range.end).map_err(io::Error::other)?;
    // SAFETY: integer arguments on a live descriptor borrowed for this call.
    check(unsafe { raw_sync_range(file.as_raw_fd(), offset, end - offset, flags) }).map(drop)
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

#[test]
fn writeback_reports_files_that_have_none() {
    let path = std::env::temp_dir().join(format!("stilra-writeback-{}", std::process::id()));
    std::fs::write(&path, b"content").unwrap();
    let file = File::open(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    start_writeback(&file, 0..7).unwrap();
    await_writeback(&file, 0..7).unwrap();

    let (reader, _writer) = io::pipe().unwrap();
    let pipe = File::from(std::os::fd::OwnedFd::from(reader));
    assert!(start_writeback(&pipe, 0..7).is_err());
}
