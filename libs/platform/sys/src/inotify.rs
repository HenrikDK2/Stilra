//! Directory watches survive atomic replacement of the target file.
use std::{
    ffi::CString,
    fs::File,
    io::{self, Read},
    ops::Range,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
};

use crate::syscall::O_NONBLOCK;

// linux/inotify.h creation flags; they equal O_NONBLOCK and O_CLOEXEC.
const IN_NONBLOCK: i32 = O_NONBLOCK;
const IN_CLOEXEC: i32 = 0o2_000_000;

// linux/inotify.h event masks.
const IN_CLOSE_WRITE: u32 = 0x0000_0008;
const IN_MOVED_TO: u32 = 0x0000_0080;
const IN_CREATE: u32 = 0x0000_0100;
const IN_Q_OVERFLOW: u32 = 0x0000_4000;
const IN_ATTRIB: u32 = 0x0000_0004;
const IN_MOVED_FROM: u32 = 0x0000_0040;
const IN_DELETE: u32 = 0x0000_0200;

/// Events that can make the watched name appear or change in its directory.
const DIRECTORY_EVENTS: u32 = IN_CLOSE_WRITE | IN_CREATE | IN_MOVED_TO | record::SELF_EVENTS;
const _: () = assert!(DIRECTORY_EVENTS == 0x108 | 0x80 | 0xC00);

// linux/inotify.h `struct inotify_event` header: s32 wd, u32 mask,
// u32 cookie, u32 len, then a NUL-padded name of `len` bytes.
const EVENT_HEADER_SIZE: usize = 16;
const EVENT_WATCH: Range<usize> = 0..4;
const EVENT_MASK: Range<usize> = 4..8;
const EVENT_NAME_LENGTH: Range<usize> = 12..16;

mod directory;
mod record;
pub use directory::DirectoryWatch;
pub use record::{DirectoryEvent, WatchId};

/// Read buffer; holds many events and always at least one whole event.
const READ_BUFFER_SIZE: usize = 4096;

/// Watch descriptor value before the first successful watch.
const NO_WATCH: i32 = -1;

unsafe extern "C" {
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_rm_watch(fd: i32, watch: i32) -> i32;
    fn inotify_add_watch(fd: i32, path: *const std::ffi::c_char, mask: u32) -> i32;
}

/// Reports changes to one file path, which may not exist yet.
///
/// Watches the directory of the nearest existing ancestor. While `ancestor`
/// is set, events only move the watch closer to the target.
pub struct Watch {
    file: File,
    /// Absolute target path.
    path: PathBuf,
    /// File name of the component watched for in the watched directory.
    name: Vec<u8>,
    /// Whether the watched directory is above the target's own directory.
    ancestor: bool,
    /// Current watch descriptor, or `NO_WATCH`.
    descriptor: i32,
}

impl Watch {
    pub fn new(path: &Path) -> io::Result<Self> {
        // SAFETY: inotify_init1 takes only flags.
        let fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };

        if fd < 0 {
            return Err(io::Error::last_os_error());
        }

        // SAFETY: successful inotify_init1 transferred this fresh descriptor to us.
        let file = unsafe { File::from_raw_fd(fd) };
        let mut watch = Self {
            file,
            path: std::path::absolute(path)?,
            name: Vec::new(),
            ancestor: false,
            descriptor: NO_WATCH,
        };

        watch.arm()?;

        Ok(watch)
    }

    fn arm(&mut self) -> io::Result<()> {
        // Watch the nearest existing parent and descend when the next component appears.
        let mut target = self.path.as_path();

        loop {
            let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let directory = CString::new(parent.as_os_str().as_bytes())?;

            // SAFETY: file is live and `directory` is NUL terminated for the
            // duration of the call.
            let watch = unsafe {
                inotify_add_watch(self.file.as_raw_fd(), directory.as_ptr(), DIRECTORY_EVENTS)
            };

            if watch >= 0 {
                if self.descriptor >= 0 && self.descriptor != watch {
                    // SAFETY: both integers belong to this live inotify instance.
                    unsafe { inotify_rm_watch(self.file.as_raw_fd(), self.descriptor) };
                }

                self.descriptor = watch;
                self.name = target
                    .file_name()
                    .ok_or(io::ErrorKind::InvalidInput)?
                    .as_bytes()
                    .to_vec();
                self.ancestor = target != self.path;

                // Close the race between failing to watch the child and watching its parent.
                if self.ancestor && target.is_dir() {
                    target = &self.path;
                    continue;
                }

                return Ok(());
            }

            let error = io::Error::last_os_error();

            if error.kind() != io::ErrorKind::NotFound {
                return Err(error);
            }

            target = parent;
        }
    }

    /// Drain pending events and report whether the target changed.
    pub fn changed(&mut self) -> io::Result<bool> {
        let mut buffer = [0u8; READ_BUFFER_SIZE];
        let mut hit = false;
        let mut lost = false;

        loop {
            let read = match self.file.read(&mut buffer) {
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };

            hit |= self.records_hit(&buffer[..read]);
            lost |= record::records(&buffer[..read]).any(|event| {
                event.directory_changed() && event.watch == Some(WatchId(self.descriptor))
            });
        }

        // The watched directory was removed or moved: watch again and report a change,
        // since the target may have been replaced meanwhile. `arm` removes the old
        // watch, which is still live after MOVE_SELF and already gone after IGNORED.
        if lost {
            self.arm()?;

            return Ok(true);
        }

        if hit && self.ancestor {
            self.arm()?;
            return Ok(!self.ancestor && self.path.exists());
        }

        Ok(hit && !self.ancestor)
    }

    /// Whether any event in `records` overflowed the queue or names the
    /// watched component.
    fn records_hit(&self, bytes: &[u8]) -> bool {
        record::records(bytes).any(|event| {
            event.overflow()
                || event.watch == Some(WatchId(self.descriptor))
                    && event.name.is_some_and(|name| name.as_bytes() == self.name)
        })
    }
}

impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
