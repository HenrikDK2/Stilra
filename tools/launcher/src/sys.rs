//! The three libc calls std lacks: `access(X_OK)`, and `openat`/`unlinkat` relative to a
//! directory descriptor, so invalidation never re-resolves a path that may have been swapped.
#![expect(unsafe_code, reason = "std exposes no openat, unlinkat or access")]

use std::ffi::{CString, c_char, c_int};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};

#[cfg(not(target_os = "linux"))]
compile_error!("the launcher's descriptor-relative invalidation supports Linux only");

#[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
pub const O_DIRECTORY: c_int = 0o40000;
#[cfg(any(target_arch = "aarch64", target_arch = "arm"))]
pub const O_NOFOLLOW: c_int = 0o100000;
#[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
pub const O_DIRECTORY: c_int = 0o200000;
#[cfg(not(any(target_arch = "aarch64", target_arch = "arm")))]
pub const O_NOFOLLOW: c_int = 0o400000;
const O_PATH: c_int = 0o10000000;
const O_CLOEXEC: c_int = 0o2000000;
const X_OK: c_int = 1;

unsafe extern "C" {
    fn access(path: *const c_char, mode: c_int) -> c_int;
    fn openat(directory: c_int, path: *const c_char, flags: c_int, ...) -> c_int;
    fn unlinkat(directory: c_int, path: *const c_char, flags: c_int) -> c_int;
}

fn c_path(value: &[u8]) -> io::Result<CString> {
    CString::new(value).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "embedded NUL"))
}

/// `os.access(path, os.X_OK)`.
pub fn executable(value: &[u8]) -> bool {
    let Ok(path) = c_path(value) else {
        return false;
    };
    // SAFETY: `path` is a valid NUL-terminated string that outlives the call.
    unsafe { access(path.as_ptr(), X_OK) == 0 }
}

/// The directory entry `name` itself (never a symlink target), opened `O_PATH` for `fstat`.
pub fn entry_at(directory: &File, name: &[u8]) -> io::Result<File> {
    let name = c_path(name)?;
    // SAFETY: the descriptor is open for this call and `name` is NUL-terminated.
    let descriptor = unsafe {
        openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            O_PATH | O_NOFOLLOW | O_CLOEXEC,
        )
    };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `openat` returned a fresh descriptor that nothing else owns.
    Ok(unsafe { File::from_raw_fd(descriptor) })
}

/// `os.unlink(name, dir_fd=directory)`.
pub fn unlink_at(directory: &File, name: &[u8]) -> io::Result<()> {
    let name = c_path(name)?;
    // SAFETY: the descriptor is open for this call and `name` is NUL-terminated.
    if unsafe { unlinkat(directory.as_raw_fd(), name.as_ptr(), 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
