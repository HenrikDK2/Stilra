//! Change notification for the entries of a set of directories.

use std::{
    ffi::CString,
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
    path::PathBuf,
};

use super::{
    IN_CLOEXEC, IN_CLOSE_WRITE, IN_CREATE, IN_MOVED_TO, IN_NONBLOCK, READ_BUFFER_SIZE,
    inotify_add_watch, inotify_init1,
};

// linux/inotify.h event masks for entries leaving a directory.
const IN_MOVED_FROM: u32 = 0x0000_0040;
const IN_ATTRIB: u32 = 0x0000_0004;
const IN_DELETE: u32 = 0x0000_0200;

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

        for directory in directories {
            let path = CString::new(directory.as_os_str().as_bytes())?;

            // SAFETY: file is live and `path` is NUL terminated for the duration of
            // the call. A failure (missing directory) leaves it unwatched.
            unsafe { inotify_add_watch(file.as_raw_fd(), path.as_ptr(), events) };
        }

        Ok(Self { file })
    }

    /// Drains pending events; `true` when there were any.
    pub fn changed(&mut self) -> io::Result<bool> {
        let mut buffer = [0u8; READ_BUFFER_SIZE];
        let mut changed = false;

        loop {
            match self.file.read(&mut buffer) {
                Ok(_) => changed = true,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(changed)
    }
}

impl AsFd for DirectoryWatch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
