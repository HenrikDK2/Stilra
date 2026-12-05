//! Nonblocking eventfd counters for cross-thread and cross-process wakeups.
use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd},
};

const EFD_SEMAPHORE: i32 = 1;
const EFD_NONBLOCK: i32 = 0x800;
const EFD_CLOEXEC: i32 = 0x80000;

unsafe extern "C" {
    fn eventfd(initial: u32, flags: i32) -> i32;
}

/// Counter descriptor. Readable while the counter is nonzero.
///
/// Counter mode: `read` returns the whole count and resets it. Semaphore
/// mode: `read` returns 1 and decrements.
pub struct EventFd(File);

impl EventFd {
    pub fn new(initial: u32, semaphore: bool) -> io::Result<Self> {
        let mut flags = EFD_NONBLOCK | EFD_CLOEXEC;

        if semaphore {
            flags |= EFD_SEMAPHORE;
        }

        // SAFETY: eventfd takes plain integers and returns a fresh descriptor.
        let raw = unsafe { eventfd(initial, flags) };

        if raw < 0 {
            return Err(io::Error::last_os_error());
        }

        // SAFETY: raw is a new descriptor that nothing else owns.
        Ok(Self(File::from(unsafe { OwnedFd::from_raw_fd(raw) })))
    }

    /// Adopt a descriptor received from a peer. The caller vouches it is an eventfd.
    pub fn from_fd(fd: OwnedFd) -> Self {
        Self(File::from(fd))
    }

    /// Duplicate the descriptor; both handles share one counter.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self(self.0.try_clone()?))
    }

    pub(crate) fn into_fd(self) -> OwnedFd {
        OwnedFd::from(self.0)
    }

    /// Add `count` to the counter. `WouldBlock` when it would overflow.
    pub fn signal(&self, count: u64) -> io::Result<()> {
        (&self.0).write_all(&count.to_ne_bytes())
    }

    /// Consume the counter. `None` when it is zero.
    pub fn read(&self) -> io::Result<Option<u64>> {
        let mut bytes = [0; 8];

        match (&self.0).read_exact(&mut bytes) {
            Ok(()) => Ok(Some(u64::from_ne_bytes(bytes))),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl AsFd for EventFd {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
