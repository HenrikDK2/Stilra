//! Unix socket credentials and stable Linux process handles.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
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
    fn pidfd_open(pid: i32, flags: u32) -> i32;
    fn pidfd_send_signal(fd: i32, signal: i32, info: *const c_void, flags: u32) -> i32;
}

/// Stable process handle obtained from a PID or a connected Unix socket.
///
/// ```no_run
/// # fn example(socket: std::os::unix::net::UnixStream) -> std::io::Result<()> {
/// let peer = stilra_sys::peercred::PeerProcess::from_socket(&socket)?;
/// peer.terminate()
/// # }
/// ```
pub struct PeerProcess(OwnedFd);

impl AsFd for PeerProcess {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl PeerProcess {
    /// Acquire before checking the target's identity. Signals cannot follow a recycled PID.
    pub fn from_pid(pid: u32) -> io::Result<Self> {
        let pid = i32::try_from(pid).map_err(|_| io::ErrorKind::InvalidInput)?;
        // SAFETY: pidfd_open takes a numeric PID and no flags.
        let fd = crate::syscall::check(unsafe { pidfd_open(pid, 0) })?;
        // SAFETY: pidfd_open returned a new descriptor owned by the caller.
        Ok(Self(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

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

    /// A pidfd becomes readable on exit. Poll failures cannot establish liveness.
    pub fn is_alive(&self) -> bool {
        matches!(
            crate::event::wait_readable(self.0.as_fd(), std::time::Duration::ZERO),
            Ok(false)
        )
    }

    pub fn suspend(&self) -> io::Result<()> {
        const SIGSTOP: i32 = 19;
        self.signal(SIGSTOP)
    }

    pub fn resume(&self) -> io::Result<()> {
        const SIGCONT: i32 = 18;
        self.signal(SIGCONT)
    }

    pub fn terminate(&self) -> io::Result<()> {
        const SIGTERM: i32 = 15;
        self.signal(SIGTERM)
    }

    pub fn force_terminate(&self) -> io::Result<()> {
        const SIGKILL: i32 = 9;
        self.signal(SIGKILL)
    }

    /// Wait for a child to stop without reaping it or polling procfs.
    #[cfg(feature = "test-switches")]
    pub fn wait_stopped(&self) -> io::Result<()> {
        const P_PIDFD: i32 = 3;
        const WSTOPPED: i32 = 2;
        unsafe extern "C" {
            fn waitid(kind: i32, id: u32, info: *mut c_void, options: i32) -> i32;
        }

        let mut info = [0u64; 16];
        // SAFETY: the pidfd is live and info is an aligned, writable Linux siginfo_t.
        crate::syscall::check(unsafe {
            waitid(
                P_PIDFD,
                self.0.as_raw_fd() as u32,
                info.as_mut_ptr().cast(),
                WSTOPPED,
            )
        })
        .map(drop)
    }

    fn signal(&self, signal: i32) -> io::Result<()> {
        // SAFETY: the owned pidfd is live. A null siginfo requests the default signal data.
        crate::syscall::check(unsafe {
            pidfd_send_signal(self.0.as_raw_fd(), signal, std::ptr::null(), 0)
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

/// When process `pid` started, in clock ticks since boot: tells it from a later process
/// with the same number.
pub fn owner_start_ticks(pid: u32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // Field 2 can contain spaces and closing parentheses. Count from field 3.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(19)?
        .parse()
        .ok()
}
