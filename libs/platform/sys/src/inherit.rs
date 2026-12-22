//! Descriptor inheritance for a single child process.
use std::{
    io,
    os::{
        fd::{AsFd, AsRawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command},
};

use crate::syscall::{F_GETFL, F_SETFD, F_SETFL, O_NONBLOCK, check, fcntl, setsid};

mod detach;
pub use detach::spawn_orphan;

/// Spawn an unprivileged helper that must exit with its spawning thread.
/// Linux clears the parent-death signal across a privileged exec.
pub fn spawn_bound(mut command: Command) -> io::Result<Child> {
    const PR_SET_PDEATHSIG: i32 = 1;
    const SIGKILL: usize = 9;

    unsafe extern "C" {
        fn prctl(option: i32, ...) -> i32;
        fn getppid() -> i32;
    }

    let parent = std::process::id();
    crate::event::restore_signals_in_child(&mut command);
    crate::file_limit::restore_in_child(&mut command);

    // SAFETY: the post-fork hook uses scalar syscall arguments and never takes
    // locks. Check the parent after registration to cover death before prctl.
    unsafe {
        command.pre_exec(move || {
            check(prctl(PR_SET_PDEATHSIG, SIGKILL, 0usize, 0usize, 0usize))?;

            if getppid() as u32 != parent {
                return Err(io::ErrorKind::Interrupted.into());
            }

            Ok(())
        });
    }

    command.spawn()
}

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

/// Make the child leader of a new session, so it outlives the parent's terminal and process
/// group. It gets the signal mask this process was started with.
pub fn new_session(command: &mut Command) {
    crate::event::restore_signals_in_child(command);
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

/// Obtain a nonblocking writer to an anonymous pipe inherited across exec.
/// Ignore standard streams and descriptors opened by this process. Mark the
/// original close-on-exec before starting threads or launching helpers.
pub fn pipe_writer(number: i32) -> Option<std::fs::File> {
    use std::{fs, os::unix::fs::OpenOptionsExt};

    const F_GETFD: i32 = 1;
    const O_ACCMODE: i32 = 3;
    const O_WRONLY: i32 = 1;
    const FD_CLOEXEC: i32 = 1;

    if number < 3 {
        return None;
    }
    let path = format!("/proc/self/fd/{number}");
    if !fs::read_link(&path)
        .ok()?
        .as_os_str()
        .as_encoded_bytes()
        .starts_with(b"pipe:[")
    {
        return None;
    }
    // SAFETY: fcntl validates the integer descriptor. These commands use no
    // pointer, and no ownership of an environment-supplied number is assumed.
    unsafe {
        if fcntl(number, F_GETFD) != 0
            || fcntl(number, F_GETFL) & O_ACCMODE != O_WRONLY
            || fcntl(number, F_SETFD, FD_CLOEXEC) != 0
        {
            return None;
        }
    }
    fs::File::options()
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(path)
        .ok()
}
