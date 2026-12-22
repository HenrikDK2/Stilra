//! Linux x86_64 message ABI shared by descriptor and credential passing.

use crate::syscall::IoVec;
use std::{
    ffi::c_void,
    io,
    os::fd::{AsRawFd, BorrowedFd},
    ptr,
};

pub(crate) const SOL_SOCKET: i32 = 1;
pub(crate) const SCM_RIGHTS: i32 = 1;
pub(crate) const MSG_CMSG_CLOEXEC: i32 = 0x4000_0000;
pub(crate) const CONTROL_HEADER_SIZE: usize = 16;
const CONTROL_ALIGNMENT: usize = 8;

unsafe extern "C" {
    pub(crate) fn sendmsg(socket: i32, message: *const MessageHeader, flags: i32) -> isize;
    pub(crate) fn recvmsg(socket: i32, message: *mut MessageHeader, flags: i32) -> isize;
}

/// Linux x86_64 message header; pointers borrow caller-owned storage during a call.
#[repr(C)]
pub(crate) struct MessageHeader {
    pub name: *mut c_void,
    pub name_len: u32,
    pub iov: *mut IoVec,
    pub iov_len: usize,
    pub control: *mut c_void,
    pub control_len: usize,
    pub flags: i32,
}

/// Stack storage with the Linux control-message alignment.
#[repr(C, align(8))]
pub(crate) struct ControlBuffer<const SIZE: usize>(pub [u8; SIZE]);

const _: () = {
    assert!(size_of::<MessageHeader>() == 56);
    assert!(align_of::<MessageHeader>() == CONTROL_ALIGNMENT);
    assert!(size_of::<IoVec>() == 16);
    assert!(align_of::<ControlBuffer<CONTROL_HEADER_SIZE>>() == CONTROL_ALIGNMENT);
};

pub(crate) const fn align(length: usize) -> usize {
    (length + CONTROL_ALIGNMENT - 1) & !(CONTROL_ALIGNMENT - 1)
}

pub(crate) fn retry_interrupted(mut call: impl FnMut() -> isize) -> io::Result<usize> {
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

/// Lengths and flags of one received message.
pub(crate) struct Arrived {
    /// Data bytes written to the buffer.
    pub bytes: usize,
    /// Bytes used in the control buffer.
    pub control: usize,
    pub flags: i32,
}

/// Receive one message into `buffer` and its control messages into `control`. Descriptors
/// arrive close-on-exec. Retries on `EINTR`.
pub(crate) fn receive<const SIZE: usize>(
    socket: BorrowedFd<'_>,
    buffer: &mut [u8],
    control: &mut ControlBuffer<SIZE>,
) -> io::Result<Arrived> {
    let mut iov = IoVec {
        ptr: buffer.as_mut_ptr().cast(),
        len: buffer.len(),
    };

    let mut header = MessageHeader {
        name: ptr::null_mut(),
        name_len: 0,
        iov: &mut iov,
        iov_len: 1,
        control: control.0.as_mut_ptr().cast(),
        control_len: SIZE,
        flags: 0,
    };

    let bytes = retry_interrupted(|| {
        // SAFETY: header points at live stack storage and the caller's buffers for the whole
        // call; the kernel writes at most the stated lengths.
        unsafe { recvmsg(socket.as_raw_fd(), &mut header, MSG_CMSG_CLOEXEC) }
    })?;

    Ok(Arrived {
        bytes,
        control: header.control_len.min(SIZE),
        flags: header.flags,
    })
}

/// Level, type and payload of each message in a received control buffer.
pub(crate) fn control_messages(mut control: &[u8]) -> impl Iterator<Item = (i32, i32, &[u8])> {
    std::iter::from_fn(move || {
        let (length, rest) = control.split_first_chunk()?;
        let (level, rest) = rest.split_first_chunk()?;
        let (kind, _) = rest.split_first_chunk()?;
        let length = usize::from_ne_bytes(*length);
        let payload = control.get(CONTROL_HEADER_SIZE..length)?;
        control = control.get(align(length)..).unwrap_or_default();

        Some((
            i32::from_ne_bytes(*level),
            i32::from_ne_bytes(*kind),
            payload,
        ))
    })
}
