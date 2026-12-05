//! Change notification for the entries of a set of directories.

use std::{
    ffi::CString,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};

use super::{
    DirectoryEvent, IN_CLOEXEC, IN_CLOSE_WRITE, IN_CREATE, IN_MOVED_TO, IN_NONBLOCK,
    READ_BUFFER_SIZE, WatchId, inotify_add_watch, inotify_init1, inotify_rm_watch, record,
};

use crate::syscall::check;

// linux/inotify.h event masks for entries leaving a directory.
const IN_MOVED_FROM: u32 = 0x0000_0040;
const IN_ATTRIB: u32 = 0x0000_0004;
const IN_MODIFY: u32 = 0x0000_0002;
const IN_DELETE: u32 = 0x0000_0200;
const IN_ONLYDIR: u32 = 0x0100_0000;

/// Every way an entry can appear, change or go away.
const ENTRY_EVENTS: u32 = IN_CLOSE_WRITE | IN_CREATE | IN_MOVED_TO | IN_MOVED_FROM | IN_DELETE;

/// Reports that some entry of the watched directories was added, rewritten, renamed
/// or removed.
///
/// Directories that do not exist when the watch is made are not watched.
///
/// ```no_run
/// use std::path::PathBuf;
/// use stilra_sys::inotify::DirectoryWatch;
///
/// let mut watch = DirectoryWatch::new(&[PathBuf::from("/usr/share/applications")])?;
///
/// if watch.changed()? {
///     // Rescan the directory.
/// }
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct DirectoryWatch {
    file: File,
    events: u32,
}

impl DirectoryWatch {
    pub fn new(directories: &[PathBuf]) -> io::Result<Self> {
        Self::with_events(directories, ENTRY_EVENTS)
    }

    /// Also watch metadata changes, such as udev granting access to a device node.
    pub fn with_attributes(directories: &[PathBuf]) -> io::Result<Self> {
        Self::with_events(directories, ENTRY_EVENTS | IN_ATTRIB)
    }

    fn with_events(directories: &[PathBuf], events: u32) -> io::Result<Self> {
        // SAFETY: inotify_init1 takes only flags.
        let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };

        if fd < 0 {
            return Err(io::Error::last_os_error());
        }

        // SAFETY: successful inotify_init1 transferred this fresh descriptor to us.
        let file = unsafe { File::from_raw_fd(fd) };

        let watch = Self { file, events };

        for directory in directories {
            // Preserve the best-effort initial list. Use add to handle errors per path.
            let path = CString::new(directory.as_os_str().as_bytes())?;
            let _ = watch.add_path(&path, events);
        }

        Ok(watch)
    }

    /// Adds a directory, including changes to the directory itself.
    /// The same directory inode can return an existing descriptor.
    pub fn add(&self, directory: &Path) -> io::Result<WatchId> {
        let path = CString::new(directory.as_os_str().as_bytes())?;
        self.add_path(
            &path,
            self.events | IN_ATTRIB | record::SELF_EVENTS | IN_ONLYDIR,
        )
    }

    /// Watch writes to a live descriptor, including anonymous files.
    pub fn watch_writes(&self, file: impl AsFd) -> io::Result<WatchId> {
        let path = CString::new(format!("/proc/self/fd/{}", file.as_fd().as_raw_fd()))?;
        self.add_path(&path, IN_MODIFY)
    }

    fn add_path(&self, path: &std::ffi::CStr, events: u32) -> io::Result<WatchId> {
        // SAFETY: file is live and path is NUL terminated for the duration of the call.
        check(unsafe { inotify_add_watch(self.file.as_raw_fd(), path.as_ptr(), events) })
            .map(WatchId)
    }

    /// Removes a descriptor returned by this watcher. Pending events may still carry it.
    pub fn remove(&self, watch: WatchId) -> io::Result<()> {
        // SAFETY: file is live and an invalid watch descriptor returns an error.
        check(unsafe { inotify_rm_watch(self.file.as_raw_fd(), watch.0) }).map(drop)
    }

    /// Reads pending notifications for a single consumer, borrowing names during each visit.
    pub fn drain(&self, mut visit: impl FnMut(DirectoryEvent<'_>)) -> io::Result<()> {
        self.read_batches(|bytes| record::records(bytes).for_each(&mut visit))
    }

    /// Drains pending events; `true` when there were any.
    pub fn changed(&mut self) -> io::Result<bool> {
        let mut changed = false;
        self.read_batches(|_| changed = true)?;

        Ok(changed)
    }

    fn read_batches(&self, mut visit: impl FnMut(&[u8])) -> io::Result<()> {
        let mut buffer = [0u8; READ_BUFFER_SIZE];

        loop {
            match (&self.file).read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(size) => visit(&buffer[..size]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }
}

impl AsFd for DirectoryWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
