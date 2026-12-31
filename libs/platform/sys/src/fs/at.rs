//! Directory-descriptor anchored filesystem operations.

use std::{
    ffi::{CString, OsStr, c_char},
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::ffi::OsStrExt,
    },
    path::{Component, Path},
};

use crate::syscall::check;

const AT_REMOVEDIR: i32 = 0x200;
const AT_NO_AUTOMOUNT: i32 = 0x0800;
const AT_EMPTY_PATH: i32 = 0x1000;
const STATX_MNT_ID: u32 = 0x0000_1000;

// Linux `struct statx`: fixed 256-byte layout on x86_64/aarch64 Linux.
#[repr(C)]
pub(crate) struct RawStatx {
    pub(crate) mask: u32,
    block_size: u32,
    attributes: u64,
    pub(crate) links: u32,
    uid: u32,
    gid: u32,
    pub(crate) mode: u16,
    spare0: u16,
    pub(crate) inode: u64,
    pub(crate) size: u64,
    blocks: u64,
    attributes_mask: u64,
    pub(crate) times: [u64; 8],
    rdev_major: u32,
    rdev_minor: u32,
    pub(crate) dev_major: u32,
    pub(crate) dev_minor: u32,
    pub(crate) mnt_id: u64,
    spare2: u64,
    spare3: [u64; 12],
}

const _: () = assert!(
    std::mem::size_of::<RawStatx>() == 256 && std::mem::offset_of!(RawStatx, mnt_id) == 144
);

unsafe extern "C" {
    #[link_name = "statx"]
    pub(crate) fn raw_statx(
        dir: i32,
        name: *const c_char,
        flags: i32,
        mask: u32,
        out: *mut RawStatx,
    ) -> i32;
    fn unlinkat(directory: i32, name: *const c_char, flags: i32) -> i32;
}

/// Returns the kernel mount ID (`STATX_MNT_ID`) for an open file descriptor without
/// triggering automounts. Fails closed if the kernel does not report `STATX_MNT_ID`.
pub fn mount_id(fd: BorrowedFd<'_>) -> io::Result<u64> {
    let mut buf = MaybeUninit::<RawStatx>::zeroed();

    // SAFETY: `fd` is borrowed for this call, `c""` is NUL-terminated, and `buf` matches
    // the size and alignment of Linux `struct statx`.
    let ret = unsafe {
        raw_statx(
            fd.as_raw_fd(),
            c"".as_ptr(),
            AT_EMPTY_PATH | AT_NO_AUTOMOUNT,
            STATX_MNT_ID,
            buf.as_mut_ptr(),
        )
    };

    if ret != 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: the successful `statx` call populated `buf`; all fields accept any bit pattern.
    let buf = unsafe { buf.assume_init() };
    if buf.mask & STATX_MNT_ID == 0 {
        return Err(io::Error::other("Kernel did not report mount ID"));
    }

    Ok(buf.mnt_id)
}

/// Removes one direct child of an open directory without following symbolic links.
///
/// Rejects empty names, `.`, `..`, path separators, and embedded NUL bytes.
pub fn unlink_at(directory: BorrowedFd<'_>, name: &OsStr, directory_entry: bool) -> io::Result<()> {
    let mut components = Path::new(name).components();

    if !matches!(components.next(), Some(Component::Normal(part)) if part == name)
        || components.next().is_some()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let name = CString::new(name.as_bytes())?;
    let flags = if directory_entry { AT_REMOVEDIR } else { 0 };

    // SAFETY: directory is borrowed for the call and name points to a NUL-terminated string.
    unsafe { check(unlinkat(directory.as_raw_fd(), name.as_ptr(), flags))? };

    Ok(())
}
