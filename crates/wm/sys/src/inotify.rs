//! Directory watches survive atomic replacement of the target file.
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

unsafe extern "C" {
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_rm_watch(fd: i32, wd: i32) -> i32;
    fn inotify_add_watch(fd: i32, path: *const std::ffi::c_char, mask: u32) -> i32;
}

pub struct Watch {
    file: File,
    path: PathBuf,
    name: Vec<u8>,
    ancestor: bool,
    descriptor: i32,
}

impl Watch {
    pub fn new(path: &Path) -> io::Result<Self> {
        // SAFETY: Linux x86_64 O_NONBLOCK | O_CLOEXEC. No pointer arguments.
        let fd = unsafe { inotify_init1(0x800 | 0x80000) };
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
            descriptor: -1,
        };
        watch.arm()?;
        Ok(watch)
    }

    fn arm(&mut self) -> io::Result<()> {
        // Watch the nearest existing parent and descend when the next component appears.
        let mut target = self.path.as_path();
        loop {
            let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
            let dir = CString::new(parent.as_os_str().as_bytes())?;
            // SAFETY: file is live and dir is NUL terminated for the duration of the call.
            let wd =
                unsafe { inotify_add_watch(self.file.as_raw_fd(), dir.as_ptr(), 0x108 | 0x80) };
            if wd >= 0 {
                if self.descriptor >= 0 && self.descriptor != wd {
                    // SAFETY: both integers belong to this live inotify instance.
                    unsafe { inotify_rm_watch(self.file.as_raw_fd(), self.descriptor) };
                }
                self.descriptor = wd;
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
            let err = io::Error::last_os_error();
            if err.kind() != io::ErrorKind::NotFound {
                return Err(err);
            }
            target = parent;
        }
    }

    pub fn changed(&mut self) -> io::Result<bool> {
        let mut buf = [0u8; 4096];
        let mut hit = false;
        loop {
            let n = match self.file.read(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            // linux/inotify.h: s32 wd, u32 mask, u32 cookie, u32 len, padded name[len].
            let mut records = &buf[..n];
            while records.len() >= 16 {
                let wd = i32::from_ne_bytes(records[..4].try_into().unwrap());
                let mask = u32::from_ne_bytes(records[4..8].try_into().unwrap());
                let len = u32::from_ne_bytes(records[12..16].try_into().unwrap()) as usize;
                let name = &records[16..16 + len];
                hit |= mask & 0x4000 != 0
                    || wd == self.descriptor
                        && name.split(|&v| v == 0).next() == Some(self.name.as_slice());
                records = &records[16 + len..];
            }
        }
        if hit && self.ancestor {
            self.arm()?;
            return Ok(!self.ancestor && self.path.exists());
        }
        Ok(hit && !self.ancestor)
    }
}

impl AsFd for Watch {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.file.as_fd()
    }
}
