//! File descriptor passing over Unix sockets with `SCM_RIGHTS`.
//!
//! Both calls take caller-provided buffers and keep the control message on the
//! stack, so a steady send/receive loop never allocates.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd},
    ptr,
};

/// Most descriptors one message carries. Extra descriptors from a peer are
/// closed by the kernel and reported through `Received::fds_truncated`.
pub const MAX_FDS: usize = 32;

const SOL_SOCKET: i32 = 1;
const SCM_RIGHTS: i32 = 1;
const MSG_CTRUNC: i32 = 0x8;
const MSG_TRUNC: i32 = 0x20;
const MSG_NOSIGNAL: i32 = 0x4000;
const MSG_CMSG_CLOEXEC: i32 = 0x4000_0000;

const FD_SIZE: usize = size_of::<RawFd>();
const CONTROL_HEADER_SIZE: usize = 16;
const CONTROL_ALIGNMENT: usize = 8;
const CONTROL_SIZE: usize = align(CONTROL_HEADER_SIZE) + align(MAX_FDS * FD_SIZE);

unsafe extern "C" {
    fn sendmsg(socket: i32, message: *const MessageHeader, flags: i32) -> isize;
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
const _: () = assert!(size_of::<IoVec>() == 16);

/// Outcome of one `recv` call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Received {
    /// Data bytes written to the buffer. Zero on a closed stream.
    pub bytes: usize,
    /// The datagram was larger than the buffer; the excess was dropped.
    pub data_truncated: bool,
    /// The peer sent more than `MAX_FDS` descriptors; the excess was closed.
    pub fds_truncated: bool,
}

const fn align(length: usize) -> usize {
    (length + CONTROL_ALIGNMENT - 1) & !(CONTROL_ALIGNMENT - 1)
}

fn retry_interrupted(mut call: impl FnMut() -> isize) -> io::Result<usize> {
    loop {
        let result = call();

        if result >= 0 {
            return Ok(result as usize);
        }

        let error = io::Error::last_os_error();

        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Send `data` with `fds` attached; returns bytes sent.
///
/// Stream sockets need at least one data byte for descriptors to travel.
/// Never raises `SIGPIPE`. `WouldBlock` surfaces on a full nonblocking socket.
pub fn send(socket: impl AsFd, data: &[u8], fds: &[BorrowedFd<'_>]) -> io::Result<usize> {
    if fds.len() > MAX_FDS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too many descriptors in one message",
        ));
    }

    let mut control = ControlBuffer([0; CONTROL_SIZE]);
    let control_len = encode_rights(&mut control.0, fds);
    let mut iov = IoVec {
        base: data.as_ptr() as *mut c_void,
        len: data.len(),
    };

    let header = MessageHeader {
        name: ptr::null_mut(),
        name_len: 0,
        iov: &mut iov,
        iov_len: 1,
        control: if fds.is_empty() {
            ptr::null_mut()
        } else {
            control.0.as_mut_ptr().cast()
        },
        control_len,
        flags: 0,
    };

    let raw_socket = socket.as_fd().as_raw_fd();

    retry_interrupted(|| {
        // SAFETY: header points at live stack storage for the whole call; the
        // kernel only reads the data and control buffers on send.
        unsafe { sendmsg(raw_socket, &header, MSG_NOSIGNAL) }
    })
}

/// Receive data into `buffer` and push attached descriptors onto `fds`.
///
/// Received descriptors are close-on-exec. Reserve `MAX_FDS` capacity in
/// `fds` once and reuse it to keep the call allocation free.
pub fn recv(socket: impl AsFd, buffer: &mut [u8], fds: &mut Vec<OwnedFd>) -> io::Result<Received> {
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

    let bytes = retry_interrupted(|| {
        // SAFETY: header points at live stack storage and the caller's buffer
        // for the whole call; the kernel writes at most the stated lengths.
        unsafe { recvmsg(raw_socket, &mut header, MSG_CMSG_CLOEXEC) }
    })?;

    let control_len = header.control_len.min(CONTROL_SIZE);
    decode_rights(&control.0[..control_len], fds);

    Ok(Received {
        bytes,
        data_truncated: header.flags & MSG_TRUNC != 0,
        fds_truncated: header.flags & MSG_CTRUNC != 0,
    })
}

/// Write one `SCM_RIGHTS` control message; returns its used length.
fn encode_rights(control: &mut [u8; CONTROL_SIZE], fds: &[BorrowedFd<'_>]) -> usize {
    if fds.is_empty() {
        return 0;
    }

    let message_len = CONTROL_HEADER_SIZE + fds.len() * FD_SIZE;
    control[0..8].copy_from_slice(&message_len.to_ne_bytes());
    control[8..12].copy_from_slice(&SOL_SOCKET.to_ne_bytes());
    control[12..16].copy_from_slice(&SCM_RIGHTS.to_ne_bytes());

    for (index, fd) in fds.iter().enumerate() {
        let start = CONTROL_HEADER_SIZE + index * FD_SIZE;
        control[start..start + FD_SIZE].copy_from_slice(&fd.as_raw_fd().to_ne_bytes());
    }

    align(message_len)
}

/// Take ownership of every descriptor in the received control messages.
fn decode_rights(control: &[u8], fds: &mut Vec<OwnedFd>) {
    let mut offset = 0;

    while offset + CONTROL_HEADER_SIZE <= control.len() {
        let message_len = usize::from_ne_bytes(control[offset..offset + 8].try_into().unwrap());

        if message_len < CONTROL_HEADER_SIZE || offset + message_len > control.len() {
            break;
        }

        let level = i32::from_ne_bytes(control[offset + 8..offset + 12].try_into().unwrap());
        let kind = i32::from_ne_bytes(control[offset + 12..offset + 16].try_into().unwrap());

        if level == SOL_SOCKET && kind == SCM_RIGHTS {
            let payload = &control[offset + CONTROL_HEADER_SIZE..offset + message_len];
            let (raw_fds, _) = payload.as_chunks::<FD_SIZE>();

            for raw in raw_fds {
                let raw_fd = RawFd::from_ne_bytes(*raw);
                // SAFETY: the kernel installed this descriptor in our table
                // for this message and nothing else owns it.
                fds.push(unsafe { OwnedFd::from_raw_fd(raw_fd) });
            }
        }

        offset += align(message_len);
    }
}
