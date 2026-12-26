//! Extended attributes of open files: list, read and write by descriptor.

use std::{
    ffi::{CString, OsStr, OsString, c_char, c_void},
    fs::File,
    io,
    os::{
        fd::AsRawFd,
        unix::ffi::{OsStrExt, OsStringExt},
    },
};

unsafe extern "C" {
    fn flistxattr(fd: i32, list: *mut c_char, size: usize) -> isize;
    fn fgetxattr(fd: i32, name: *const c_char, value: *mut c_void, size: usize) -> isize;
    fn fsetxattr(
        fd: i32,
        name: *const c_char,
        value: *const c_void,
        size: usize,
        flags: i32,
    ) -> i32;
}

/// Attribute holding the access ACL of a file or directory.
pub const ACL_ACCESS: &str = "system.posix_acl_access";
/// Attribute holding the inheritable default ACL of a directory.
pub const ACL_DEFAULT: &str = "system.posix_acl_default";

fn sized(mut call: impl FnMut(*mut u8, usize) -> isize) -> io::Result<Vec<u8>> {
    // The size can change between the probe and the read; retry a few times.
    for _ in 0..4 {
        let size = call(std::ptr::null_mut(), 0);
        if size < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buffer = vec![0u8; size as usize];
        let read = call(buffer.as_mut_ptr(), buffer.len());
        if read >= 0 {
            buffer.truncate(read as usize);
            return Ok(buffer);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(34) {
            return Err(error);
        }
    }
    Err(io::Error::other("Extended attributes keep changing"))
}

/// Names of all attributes the caller may see.
pub fn list(file: &File) -> io::Result<Vec<OsString>> {
    let bytes = sized(|buffer, size| {
        // SAFETY: the buffer is null with size 0, or valid for `size` bytes.
        unsafe { flistxattr(file.as_raw_fd(), buffer.cast(), size) }
    })?;

    Ok(bytes
        .split(|&byte| byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| OsString::from_vec(name.to_vec()))
        .collect())
}

/// Value of one attribute.
pub fn get(file: &File, name: &OsStr) -> io::Result<Vec<u8>> {
    let name = CString::new(name.as_bytes())?;

    sized(|buffer, size| {
        // SAFETY: the name is NUL-terminated; the buffer is null with size 0, or valid.
        unsafe { fgetxattr(file.as_raw_fd(), name.as_ptr(), buffer.cast(), size) }
    })
}

/// Create or replace one attribute.
pub fn set(file: &File, name: &OsStr, value: &[u8]) -> io::Result<()> {
    let name = CString::new(name.as_bytes())?;

    // SAFETY: the name is NUL-terminated and the value is valid for its length.
    let result = unsafe {
        fsetxattr(
            file.as_raw_fd(),
            name.as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
        )
    };

    stilra_sys_runtime::syscall::check(result).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_attributes_round_trip_when_the_filesystem_allows_them() {
        let file = tempfile_in_cwd();
        if set(&file, OsStr::new("user.stilra"), b"value").is_err() {
            return;
        }
        assert!(
            list(&file)
                .unwrap()
                .iter()
                .any(|name| name == "user.stilra")
        );
        assert_eq!(get(&file, OsStr::new("user.stilra")).unwrap(), b"value");
    }

    fn tempfile_in_cwd() -> File {
        let path = std::env::temp_dir().join(format!("stilra-xattr-{}", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        std::fs::remove_file(path).unwrap();
        file
    }
}
