//! Credentials of the process on the other end of a Unix socket.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
};

const SOL_SOCKET: i32 = 1;
const SO_PEERCRED: i32 = 17;
const SO_PEERPIDFD: i32 = 77;

unsafe extern "C" {
    fn getsockopt(
        socket: i32,
        level: i32,
        option: i32,
        value: *mut c_void,
        length: *mut u32,
    ) -> i32;
    fn geteuid() -> u32;
    fn pidfd_send_signal(fd: i32, signal: i32, info: *const c_void, flags: u32) -> i32;
}

/// Stable process handle for the peer of a connected Unix socket.
///
/// ```no_run
/// # fn example(socket: std::os::unix::net::UnixStream) -> std::io::Result<()> {
/// let peer = stilra_sys::peercred::PeerProcess::from_socket(&socket)?;
/// peer.terminate()
/// # }
/// ```
pub struct PeerProcess(OwnedFd);

impl PeerProcess {
    pub fn from_socket(socket: impl AsFd) -> io::Result<Self> {
        let mut fd = -1i32;
        let mut length = size_of::<i32>() as u32;
        // SAFETY: fd and length are live writable scalars of the specified sizes.
        crate::syscall::check(unsafe {
            getsockopt(
                socket.as_fd().as_raw_fd(),
                SOL_SOCKET,
                SO_PEERPIDFD,
                (&mut fd as *mut i32).cast(),
                &mut length,
            )
        })?;

        // SAFETY: a successful SO_PEERPIDFD returns a new descriptor owned by the caller.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub fn terminate(&self) -> io::Result<()> {
        const SIGTERM: i32 = 15;
        // SAFETY: the owned pidfd is live. A null siginfo requests the default signal data.
        crate::syscall::check(unsafe {
            pidfd_send_signal(self.0.as_raw_fd(), SIGTERM, std::ptr::null(), 0)
        })
        .map(drop)
    }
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

/// Effective uid of this process.
pub fn effective_uid() -> u32 {
    // SAFETY: geteuid takes no arguments and cannot fail.
    unsafe { geteuid() }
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
