//! Linux x86_64 message ABI shared by descriptor and credential passing.

use crate::syscall::IoVec;
use std::{ffi::c_void, io};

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
