//! Directory-descriptor anchored filesystem operations.

use std::{
    ffi::{CString, OsStr, c_char},
    io,
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::ffi::OsStrExt,
    },
    path::{Component, Path},
};

use crate::syscall::check;

const AT_REMOVEDIR: i32 = 0x200;

unsafe extern "C" {
    fn unlinkat(directory: i32, name: *const c_char, flags: i32) -> i32;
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
