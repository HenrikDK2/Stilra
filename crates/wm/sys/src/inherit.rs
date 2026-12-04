//! Descriptor inheritance for a single child process.
use std::{
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::process::CommandExt,
    },
    process::Command,
};

unsafe extern "C" {
    fn fcntl(fd: i32, command: i32, ...) -> i32;
}

/// Keep an owned duplicate alive through fork and pass its number to the child.
pub fn descriptor(command: &mut Command, fd: impl AsFd) -> io::Result<i32> {
    let owned = fd.as_fd().try_clone_to_owned()?;
    let number = owned.as_raw_fd();
    // SAFETY: the closure owns the duplicate and only calls async-signal-safe
    // fcntl in the child. F_SETFD changes flags on that child's descriptor.
    unsafe {
        command.pre_exec(move || {
            if fcntl(owned.as_raw_fd(), 2, 0) < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    Ok(number)
}

/// Configure a received clipboard destination for event-driven writes.
pub fn nonblocking(fd: impl AsFd) -> io::Result<()> {
    let fd = fd.as_fd().as_raw_fd();
    // SAFETY: fd is borrowed throughout. F_GETFL takes no argument and
    // F_SETFL takes the original flags with Linux O_NONBLOCK added.
    unsafe {
        let flags = fcntl(fd, 3);
        if flags < 0 || fcntl(fd, 4, flags | 0x800) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}
