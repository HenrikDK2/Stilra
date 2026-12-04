//! Credentials of the process on the other end of a Unix socket.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd},
};

const SOL_SOCKET: i32 = 1;
const SO_PEERCRED: i32 = 17;

unsafe extern "C" {
    fn getsockopt(
        socket: i32,
        level: i32,
        option: i32,
        value: *mut c_void,
        length: *mut u32,
    ) -> i32;
}

/// Linux `struct ucred`.
#[repr(C)]
#[derive(Default)]
struct Ucred {
    pid: i32,
    uid: u32,
    gid: u32,
}

/// Process identity captured by the kernel when the connection was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerCredentials {
    pub pid: u32,
    pub uid: u32,
    pub gid: u32,
}

/// Read `SO_PEERCRED` from a connected Unix socket.
pub fn peer_credentials(socket: impl AsFd) -> io::Result<PeerCredentials> {
    let mut credentials = Ucred::default();
    let mut length = size_of::<Ucred>() as u32;

    // SAFETY: value points at a live Ucred and length states its size.
    let status = unsafe {
        getsockopt(
            socket.as_fd().as_raw_fd(),
            SOL_SOCKET,
            SO_PEERCRED,
            (&mut credentials as *mut Ucred).cast(),
            &mut length,
        )
    };

    if status < 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(PeerCredentials {
        pid: credentials.pid as u32,
        uid: credentials.uid,
        gid: credentials.gid,
    })
}
