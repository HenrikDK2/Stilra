//! Sender credentials attached by the kernel to Unix socket messages
//! (`SO_PASSCRED`, `SCM_CREDENTIALS`).
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd},
    ptr,
};

const SOL_SOCKET: i32 = 1;
const SO_PASSCRED: i32 = 16;
const SCM_CREDENTIALS: i32 = 2;
const CONTROL_HEADER_SIZE: usize = 16;
const UCRED_SIZE: usize = 12;
/// `CMSG_SPACE(sizeof(struct ucred))`.
const CONTROL_SIZE: usize = CONTROL_HEADER_SIZE + 16;

unsafe extern "C" {
    fn setsockopt(socket: i32, level: i32, option: i32, value: *const c_void, length: u32) -> i32;
    fn recvmsg(socket: i32, message: *mut MessageHeader, flags: i32) -> isize;
}

/// Linux x86_64 `struct iovec`.
#[repr(C)]
struct IoVec {
    base: *mut c_void,
    len: usize,
}

/// Linux x86_64 `struct msghdr`.
#[repr(C)]
struct MessageHeader {
    name: *mut c_void,
    name_len: u32,
    iov: *mut IoVec,
    iov_len: usize,
    control: *mut c_void,
    control_len: usize,
    flags: i32,
}

/// Stack storage for one control message, aligned like `struct cmsghdr`.
#[repr(C, align(8))]
struct ControlBuffer([u8; CONTROL_SIZE]);

const _: () = assert!(size_of::<MessageHeader>() == 56);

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
    let mut iov = IoVec {
        base: buffer.as_mut_ptr().cast(),
        len: buffer.len(),
    };

    let mut header = MessageHeader {
        name: ptr::null_mut(),
        name_len: 0,
        iov: &mut iov,
        iov_len: 1,
        control: control.0.as_mut_ptr().cast(),
        control_len: CONTROL_SIZE,
        flags: 0,
    };

    let raw_socket = socket.as_fd().as_raw_fd();

    let bytes = loop {
        // SAFETY: header points at live stack storage and the caller's buffer for the whole
        // call; the kernel writes at most the stated lengths.
        let result = unsafe { recvmsg(raw_socket, &mut header, 0) };

        if result >= 0 {
            break result as usize;
        }

        let error = io::Error::last_os_error();

        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    };

    let control_len = header.control_len.min(CONTROL_SIZE);

    Ok((bytes, decode(&control.0[..control_len])))
}

/// The first `SCM_CREDENTIALS` message in a received control buffer.
fn decode(control: &[u8]) -> Option<Credentials> {
    let mut offset = 0;

    while offset + CONTROL_HEADER_SIZE <= control.len() {
        let message_len = usize::from_ne_bytes(control[offset..offset + 8].try_into().ok()?);

        if message_len < CONTROL_HEADER_SIZE || offset + message_len > control.len() {
            return None;
        }

        let level = i32::from_ne_bytes(control[offset + 8..offset + 12].try_into().ok()?);
        let kind = i32::from_ne_bytes(control[offset + 12..offset + 16].try_into().ok()?);
        let payload = &control[offset + CONTROL_HEADER_SIZE..offset + message_len];

        if level == SOL_SOCKET && kind == SCM_CREDENTIALS && payload.len() >= UCRED_SIZE {
            let word = |at: usize| payload[at..at + 4].try_into().ok();

            return Some(Credentials {
                pid: i32::from_ne_bytes(word(0)?),
                uid: u32::from_ne_bytes(word(4)?),
                gid: u32::from_ne_bytes(word(8)?),
            });
        }

        offset += (message_len + 7) & !7;
    }

    None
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
}
