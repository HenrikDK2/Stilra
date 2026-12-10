//! Blocking on a descriptor with a real-time limit, for waits on child processes.
//!
//! The only unsafe code of the harness: one `poll(2)` call. `stilra-sys` has no safe
//! wait-with-timeout yet (its poll wrappers are private); move this there when it does.

#![expect(unsafe_code, reason = "poll(2) on one borrowed descriptor")]

use std::{
    io,
    os::fd::{AsRawFd, BorrowedFd},
    time::Duration,
};

const POLLIN: i16 = 0x0001;
const EINTR: i32 = 4;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

unsafe extern "C" {
    fn poll(fds: *mut PollFd, count: u64, timeout: i32) -> i32;
}

/// Blocks until `fd` is readable or `limit` passed; returns whether it is readable.
pub(crate) fn readable(fd: BorrowedFd<'_>, limit: Duration) -> io::Result<bool> {
    let timeout = i32::try_from(limit.as_millis()).unwrap_or(i32::MAX);
    let mut entry = PollFd {
        fd: fd.as_raw_fd(),
        events: POLLIN,
        revents: 0,
    };

    loop {
        // SAFETY: one exclusive, live pollfd and a count of 1; `fd` is borrowed for
        // the whole call, so the descriptor cannot be closed or reused meanwhile.
        let ready = unsafe { poll(&mut entry, 1, timeout) };

        match ready {
            0 => return Ok(false),
            ready if ready > 0 => return Ok(entry.revents & POLLIN != 0),
            _ => {
                let error = io::Error::last_os_error();

                if error.raw_os_error() != Some(EINTR) {
                    return Err(error);
                }
            }
        }
    }
}
