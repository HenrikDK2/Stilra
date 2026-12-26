//! Changing and removing epoll subscriptions.
use std::{io, os::fd::BorrowedFd};

use super::{
    EPOLL_CTL_ADD, EPOLL_CTL_DEL, EPOLL_CTL_MOD, EPOLLIN, EPOLLOUT, EPOLLPRI, EpollEvent, Poll,
};

/// Readiness kinds requested for one descriptor.
fn readiness_flags(read: bool, write: bool, priority: bool) -> u32 {
    let mut flags = 0;

    if read {
        flags |= EPOLLIN;
    }

    if priority {
        flags |= EPOLLPRI;
    }

    if write {
        flags |= EPOLLOUT;
    }

    flags
}

impl Poll {
    /// Register or update a service descriptor, including sysfs priority events.
    pub fn watch_service(
        &self,
        fd: BorrowedFd,
        token: u64,
        read: bool,
        write: bool,
        priority: bool,
    ) -> io::Result<()> {
        let mut event = EpollEvent {
            flags: readiness_flags(read, write, priority),
            token,
        };

        // Update an existing registration first; add the descriptor when it is not watched yet.
        match self.control(EPOLL_CTL_MOD, fd, Some(&mut event)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.control(EPOLL_CTL_ADD, fd, Some(&mut event))
            }
            other => other,
        }
    }

    /// Stop reporting `fd`.
    pub fn unwatch(&self, fd: BorrowedFd) -> io::Result<()> {
        self.control(EPOLL_CTL_DEL, fd, None)
    }

    /// Replace the readiness kinds reported for an already watched `fd`.
    pub fn interest(&self, fd: BorrowedFd, token: u64, read: bool, write: bool) -> io::Result<()> {
        let mut event = EpollEvent {
            flags: readiness_flags(read, write, false),
            token,
        };

        self.control(EPOLL_CTL_MOD, fd, Some(&mut event))
    }
}
