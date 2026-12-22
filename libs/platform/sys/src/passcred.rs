//! Sender credentials attached by the kernel to Unix socket messages
//! (`SO_PASSCRED`, `SCM_CREDENTIALS`).
use crate::socket_message::{
    Arrived, CONTROL_HEADER_SIZE, ControlBuffer, SCM_RIGHTS, SOL_SOCKET, control_messages, receive,
};
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd},
};

const SO_PASSCRED: i32 = 16;
const SCM_CREDENTIALS: i32 = 2;
/// `CMSG_SPACE(sizeof(struct ucred))`.
const CONTROL_SIZE: usize = CONTROL_HEADER_SIZE + 16;

unsafe extern "C" {
    fn close(fd: i32) -> i32;
    fn setsockopt(socket: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
}

/// The sender identity the kernel attached to one message (`struct ucred`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Credentials {
    pub pid: i32,
    pub uid: u32,
    pub gid: u32,
}

/// Ask the kernel to attach `SCM_CREDENTIALS` to every message `socket` receives.
pub fn enable(socket: impl AsFd) -> io::Result<()> {
    let on = 1i32;

    // SAFETY: value points at a live i32 and length states its size.
    crate::syscall::check(unsafe {
        setsockopt(
            socket.as_fd().as_raw_fd(),
            SOL_SOCKET,
            SO_PASSCRED,
            (&on as *const i32).cast(),
            size_of::<i32>() as u32,
        )
    })
    .map(drop)
}

/// Receive one message into `buffer`; returns its length and the sender credentials when
/// the kernel attached them (after [`enable`]). Retries on `EINTR`; a receive timeout
/// surfaces as `WouldBlock`.
pub fn recv(socket: impl AsFd, buffer: &mut [u8]) -> io::Result<(usize, Option<Credentials>)> {
    let mut control = ControlBuffer([0; CONTROL_SIZE]);
    let Arrived {
        bytes,
        control: used,
        ..
    } = receive(socket.as_fd(), buffer, &mut control)?;

    Ok((bytes, decode(&control.0[..used])))
}

/// The first `SCM_CREDENTIALS` message in a received control buffer. Any unexpected
/// `SCM_RIGHTS` descriptors attached by the peer are closed so they cannot leak.
fn decode(control: &[u8]) -> Option<Credentials> {
    let mut credentials = None;

    for (level, kind, payload) in control_messages(control) {
        if level == SOL_SOCKET && kind == SCM_CREDENTIALS && credentials.is_none() {
            if let [pid, uid, gid, ..] = payload.as_chunks().0 {
                credentials = Some(Credentials {
                    pid: i32::from_ne_bytes(*pid),
                    uid: u32::from_ne_bytes(*uid),
                    gid: u32::from_ne_bytes(*gid),
                });
            }
        } else if level == SOL_SOCKET && kind == SCM_RIGHTS {
            for &chunk in payload.as_chunks::<4>().0 {
                let fd = i32::from_ne_bytes(chunk);

                if fd >= 0 {
                    // SAFETY: `fd` was just installed in this process's descriptor table by
                    // the kernel via `recvmsg` and is not owned by any other handle.
                    unsafe { close(fd) };
                }
            }
        }
    }

    credentials
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn receives_own_credentials() {
        let (left, right) = UnixDatagram::pair().unwrap();
        enable(&right).unwrap();
        left.send(b"ok").unwrap();
        let mut buffer = [0; 16];
        let (bytes, credentials) = recv(&right, &mut buffer).unwrap();

        assert_eq!(&buffer[..bytes], b"ok");
        assert_eq!(credentials.unwrap().pid as u32, std::process::id());
    }

    #[test]
    fn no_credentials_without_passcred() {
        let (left, right) = UnixDatagram::pair().unwrap();
        left.send(b"x").unwrap();
        let mut buffer = [0; 16];

        assert_eq!(recv(&right, &mut buffer).unwrap(), (1, None));
    }

    #[test]
    fn unexpected_scm_rights_descriptors_are_closed() {
        let (left, right) = UnixDatagram::pair().unwrap();
        let (pipe_r, pipe_w) = std::io::pipe().unwrap();
        let sent = crate::ancillary::send(&left, b"x", &[pipe_w.as_fd()]).unwrap();
        assert_eq!(sent, 1);

        // Drop our write end; if `recv` closes the duplicate it receives, `pipe_r` hits EOF.
        drop(pipe_w);

        let mut buffer = [0; 16];
        let (bytes, _) = recv(&right, &mut buffer).unwrap();
        assert_eq!(bytes, 1);

        let mut read_buf = [0u8; 1];
        assert_eq!(std::io::Read::read(&mut &pipe_r, &mut read_buf).unwrap(), 0);
    }
}
