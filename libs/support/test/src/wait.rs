use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;
use stilra_sys::event::{Poll, Timer};

/// How long a wait blocks before the test is declared hung.
pub const HANG_TIMEOUT: Duration = Duration::from_secs(5);

/// A test watchdog follows wall time even when the session clock is frozen.
/// Share it across successive wakeups, including nested waits.
#[derive(Debug, Clone, Copy)]
pub struct Deadline(std::time::Instant);

impl Deadline {
    pub fn after(timeout: Duration) -> Self {
        Self(std::time::Instant::now() + timeout)
    }
    pub fn remaining(self) -> Duration {
        self.0.saturating_duration_since(std::time::Instant::now())
    }
}

/// Epoll tokens of one wait.
const TOKEN_READABLE: u64 = 1;
const TOKEN_WRITABLE: u64 = 2;
const TOKEN_TIMEOUT: u64 = 3;

/// What a descriptor became ready for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Readable,
    Writable,
}

/// Blocks until `fd` is readable. Panics after [`HANG_TIMEOUT`].
///
/// ```
/// use stilra_test::wait_readable;
/// use std::io::Write;
/// use std::os::fd::AsFd;
/// use std::os::unix::net::UnixStream;
///
/// let (mut writer, reader) = UnixStream::pair().unwrap();
/// writer.write_all(b"x").unwrap();
/// wait_readable(reader.as_fd());
/// ```
pub fn wait_readable(fd: BorrowedFd) {
    assert_eq!(wait_ready(fd, false), Ready::Readable);
}

/// Blocks until `fd` is readable, or writable when `want_write` is set, and
/// says which. Panics after [`HANG_TIMEOUT`].
///
/// Pass a connection's own `wants_write()` so a full send buffer wakes the
/// wait and the caller can flush.
///
/// ```text
/// use stilra_test::{Ready, wait_ready};
/// use std::os::fd::AsFd;
/// use std::os::unix::net::UnixStream;
///
/// let (left, _right) = UnixStream::pair().unwrap();
/// // An empty socket is writable at once and not readable.
/// assert_eq!(wait_ready(left.as_fd(), true), Ready::Writable);
/// ```
pub fn wait_ready(fd: BorrowedFd, want_write: bool) -> Ready {
    try_wait_ready(fd, want_write, HANG_TIMEOUT).expect("descriptor wait failed")
}

/// Calls `condition` until it returns true, blocking for `fd` to become
/// readable between calls. Panics after [`HANG_TIMEOUT`] without readiness.
///
/// `condition` drains what is available and reports whether the wait is over.
/// It runs once before any blocking, so data buffered earlier satisfies it
/// without a wait.
///
/// ```text
/// use stilra_test::wait_until;
/// use std::io::{Read, Write};
/// use std::os::fd::AsFd;
/// use std::os::unix::net::UnixStream;
///
/// let (mut writer, mut reader) = UnixStream::pair().unwrap();
/// writer.write_all(b"ping").unwrap();
///
/// let mut received: Vec<u8> = Vec::new();
/// let fd = reader.as_fd().try_clone_to_owned().unwrap();
/// wait_until(fd.as_fd(), || {
///     let mut buffer = [0; 4];
///     let count = reader.read(&mut buffer).unwrap_or(0);
///     received.extend(&buffer[..count]);
///     received.len() == 4
/// });
/// assert_eq!(received, b"ping");
/// ```
pub fn wait_until(fd: BorrowedFd, condition: impl FnMut() -> bool) {
    let start = std::time::Instant::now();
    until(fd, condition, || start.elapsed()).expect("condition wait failed");
}

fn until(
    fd: BorrowedFd,
    mut condition: impl FnMut() -> bool,
    mut elapsed: impl FnMut() -> Duration,
) -> io::Result<()> {
    while !condition() {
        let left = HANG_TIMEOUT.saturating_sub(elapsed());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }

        try_wait_ready(fd, false, left)?;
    }
    Ok(())
}

fn try_wait_ready(fd: BorrowedFd, want_write: bool, timeout: Duration) -> io::Result<Ready> {
    let poll = Poll::new()?;
    let timer = Timer::new()?;
    timer.set(u64::try_from(timeout.as_nanos()).unwrap())?;
    timer.watch(&poll, TOKEN_TIMEOUT)?;
    poll.watch(fd, TOKEN_READABLE)?;

    // One epoll entry reports one token, so write interest needs its own
    // entry: a duplicate descriptor is a separate registration.
    let writer = if want_write {
        let writer = fd.try_clone_to_owned()?;
        poll.watch_service(writer.as_fd(), TOKEN_WRITABLE, false, true, false)?;
        Some(writer)
    } else {
        None
    };

    let token = poll.wait()?;
    drop(writer);

    match token {
        TOKEN_READABLE => Ok(Ready::Readable),
        TOKEN_WRITABLE => Ok(Ready::Writable),
        _ => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            format!("descriptor not ready after {timeout:?}"),
        )),
    }
}

#[test]
fn readable_forever_does_not_restart_the_budget() {
    let (a, b) = std::os::unix::net::UnixStream::pair().unwrap();
    drop(a);
    let mut tick = 0;
    let result = until(
        b.as_fd(),
        || false,
        || {
            tick += 1;
            Duration::from_secs(tick)
        },
    );
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert_eq!(tick, HANG_TIMEOUT.as_secs());
}
