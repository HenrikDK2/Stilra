//! Atomic rename with an exclusive destination.

use std::{ffi::CString, io, os::unix::ffi::OsStrExt, path::Path};

const AT_FDCWD: i32 = -100;
const RENAME_NOREPLACE: u32 = 1;

unsafe extern "C" {
    fn renameat2(
        old_directory: i32,
        old_path: *const std::ffi::c_char,
        new_directory: i32,
        new_path: *const std::ffi::c_char,
        flags: u32,
    ) -> i32;
}

/// Moves `source` to `destination`, returning AlreadyExists if the destination exists.
pub fn exclusive(source: &Path, destination: &Path) -> io::Result<()> {
    let source = CString::new(source.as_os_str().as_bytes())?;
    let destination = CString::new(destination.as_os_str().as_bytes())?;

    // SAFETY: Both strings are live and NUL-terminated. AT_FDCWD uses the current directory.
    let result = unsafe {
        renameat2(
            AT_FDCWD,
            source.as_ptr(),
            AT_FDCWD,
            destination.as_ptr(),
            RENAME_NOREPLACE,
        )
    };

    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
