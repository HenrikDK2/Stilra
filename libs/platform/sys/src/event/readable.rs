//! Blocking until one descriptor is readable, with a real-time limit.

use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
    time::Duration,
};

const POLLIN: i16 = 0x0001;

/// poll.h, struct pollfd.
#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn poll(fds: *mut PollFd, count: usize, timeout: i32) -> i32;
}

/// Blocks until `fd` is readable or `limit` passed (whole milliseconds, rounded down);
/// returns whether it is readable. A signal (EINTR) restarts the full limit.
/// Readable includes hang-up and error, which a following read reports.
pub fn wait_readable(fd: BorrowedFd<'_>, limit: Duration) -> io::Result<bool> {
    let timeout = i32::try_from(limit.as_millis()).unwrap_or(i32::MAX);
    let mut entry = PollFd {
        fd: fd.as_raw_fd(),
        events: POLLIN,
        revents: 0,
    };

    loop {
        // SAFETY: the count of 1 matches the single exclusive `entry`, live and writable
        // for the whole call; `fd` is borrowed throughout, so it cannot be closed or reused.
        let ready = unsafe { poll(&mut entry, 1, timeout) };

        if ready >= 0 {
            return Ok(ready > 0 && entry.revents != 0);
        }

        let error = io::Error::last_os_error();

        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wait_readable;
    use std::{io::Write, os::fd::AsFd, os::unix::net::UnixStream, time::Duration};

    #[test]
    fn reports_readiness_and_times_out() {
        let (mut writer, reader) = UnixStream::pair().expect("socket pair");

        assert!(!wait_readable(reader.as_fd(), Duration::ZERO).expect("poll"));

        writer.write_all(b"x").expect("write");

        assert!(wait_readable(reader.as_fd(), Duration::from_secs(5)).expect("poll"));
    }
}
