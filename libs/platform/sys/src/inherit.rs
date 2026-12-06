//! Descriptor inheritance for a single child process.
use std::{
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::process::CommandExt,
    },
    process::Command,
};

use crate::syscall::{F_GETFL, F_SETFD, F_SETFL, O_NONBLOCK, check, fcntl, setsid};

mod detach;
pub use detach::spawn_orphan;

/// Keep an owned duplicate alive through fork and pass its number to the child.
pub fn descriptor(command: &mut Command, fd: impl AsFd) -> io::Result<i32> {
    let owned = fd.as_fd().try_clone_to_owned()?;
    let number = owned.as_raw_fd();

    // SAFETY: the closure owns the duplicate and only calls async-signal-safe
    // fcntl in the child. F_SETFD changes flags on that child's descriptor.
    unsafe {
        command.pre_exec(move || {
            // Clearing every descriptor flag drops FD_CLOEXEC.
            check(fcntl(owned.as_raw_fd(), F_SETFD, 0)).map(drop)
        });
    }

    Ok(number)
}

/// Make the child leader of a new session, so it outlives the parent's terminal and process group.
pub fn new_session(command: &mut Command) {
    // SAFETY: the closure calls only setsid, which is async-signal-safe, between fork and exec.
    unsafe {
        command.pre_exec(|| check(setsid()).map(drop));
    }
}

/// Configure a received clipboard destination for event-driven writes.
pub fn nonblocking(fd: impl AsFd) -> io::Result<()> {
    let fd = fd.as_fd().as_raw_fd();

    // SAFETY: fd is borrowed throughout. F_GETFL takes no argument and
    // F_SETFL takes the original flags with Linux O_NONBLOCK added.
    unsafe {
        let flags = check(fcntl(fd, F_GETFL))?;
        check(fcntl(fd, F_SETFL, flags | O_NONBLOCK))?;
    }

    Ok(())
}
