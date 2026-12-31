//! Zero-allocation directory-descriptor traversal primitives (`getdents64`, `openat`, `statx`).

use std::{
    ffi::{CStr, CString, c_char, c_long},
    io,
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::Path,
};

use crate::{
    fs::{RawStatx, raw_statx},
    syscall::check,
};

const AT_FDCWD: i32 = -100;
const AT_SYMLINK_NOFOLLOW: i32 = 0x100;
const AT_NO_AUTOMOUNT: i32 = 0x0800;
const AT_EMPTY_PATH: i32 = 0x1000;

const STATX_TYPE: u32 = 0x0001;
const STATX_NLINK: u32 = 0x0004;
const STATX_MTIME: u32 = 0x0040;
const STATX_INO: u32 = 0x0100;
const STATX_SIZE: u32 = 0x0200;
const WALK_STATX_MASK: u32 = STATX_TYPE | STATX_NLINK | STATX_MTIME | STATX_INO | STATX_SIZE;

const O_RDONLY: i32 = 0;
const O_DIRECTORY: i32 = 0o200000;
const O_NOFOLLOW: i32 = 0o400000;
const O_CLOEXEC: i32 = 0o2000000;
const DIR_OPEN_FLAGS: i32 = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;

const SYS_GETDENTS64: c_long = 217;
/// Offset of `d_name` in Linux `struct linux_dirent64`: u64 ino + i64 off + u16 reclen + u8 type.
const DIRENT_NAME_OFFSET: usize = 19;

unsafe extern "C" {
    fn openat(dirfd: i32, pathname: *const c_char, flags: i32, ...) -> i32;
    fn syscall(number: c_long, ...) -> c_long;
}

/// Metadata needed while walking a directory tree without following symbolic links.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WalkStat {
    /// `st_mode` file type and permission bits.
    pub mode: u32,
    pub size: u64,
    /// Whole seconds since the Unix epoch.
    pub modified: i64,
    pub ino: u64,
    pub nlink: u32,
    pub dev: (u32, u32),
}

impl WalkStat {
    const TYPE_MASK: u32 = 0o170000;

    pub fn is_directory(&self) -> bool {
        self.mode & Self::TYPE_MASK == 0o040000
    }
}

/// Opens the directory at `path` without following a final symbolic link.
pub fn open_dir_path(path: &Path) -> io::Result<OwnedFd> {
    let name = CString::new(path.as_os_str().as_bytes())?;

    // SAFETY: `AT_FDCWD` is valid, `name` is NUL-terminated for this call, and `DIR_OPEN_FLAGS`
    // does not include `O_CREAT` or `O_TMPFILE` so no mode argument is read.
    let fd = unsafe { openat(AT_FDCWD, name.as_ptr(), DIR_OPEN_FLAGS) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `openat` returned a newly opened, owned file descriptor with `O_CLOEXEC`.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Opens a direct child directory `name` of `parent` without following symbolic links.
///
/// Rejects empty names, `.`, `..`, and names containing `/`.
pub fn open_dir_at(parent: BorrowedFd<'_>, name: &CStr) -> io::Result<OwnedFd> {
    let bytes = name.to_bytes();
    if bytes.is_empty() || bytes == b"." || bytes == b".." || bytes.contains(&b'/') {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    // SAFETY: `parent` is borrowed for this call, `name` is NUL-terminated, and `DIR_OPEN_FLAGS`
    // does not require a variadic mode argument.
    let fd = unsafe { openat(parent.as_raw_fd(), name.as_ptr(), DIR_OPEN_FLAGS) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `openat` returned a newly opened, owned file descriptor with `O_CLOEXEC`.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// Stats the direct child `name` of `dir` without following symbolic links or automounts.
pub fn stat_cstr_at(dir: BorrowedFd<'_>, name: &CStr) -> io::Result<WalkStat> {
    stat_walk(dir, name, AT_SYMLINK_NOFOLLOW | AT_NO_AUTOMOUNT)
}

/// Stats the open directory descriptor itself without triggering automounts.
pub fn stat_open_walk(dir: BorrowedFd<'_>) -> io::Result<WalkStat> {
    stat_walk(dir, c"", AT_EMPTY_PATH | AT_NO_AUTOMOUNT)
}

fn stat_walk(dir: BorrowedFd<'_>, name: &CStr, flags: i32) -> io::Result<WalkStat> {
    let mut out = MaybeUninit::<RawStatx>::zeroed();

    // SAFETY: `dir` is borrowed for this call, `name` is NUL-terminated, and `out` matches
    // the size and alignment of Linux `struct statx`.
    unsafe {
        check(raw_statx(
            dir.as_raw_fd(),
            name.as_ptr(),
            flags,
            WALK_STATX_MASK,
            out.as_mut_ptr(),
        ))?;
    }

    // SAFETY: the successful `statx` call populated `out`; all fields accept any bit pattern.
    let out = unsafe { out.assume_init() };

    Ok(WalkStat {
        mode: u32::from(out.mode),
        size: out.size,
        modified: out.times[6] as i64,
        ino: out.inode,
        nlink: out.links,
        dev: (out.dev_major, out.dev_minor),
    })
}

/// Streams all directory entries of `dir` (skipping `.` and `..`) using `getdents64` into
/// caller-owned `buf`, passing each NUL-terminated name and `d_type` byte to `visit`.
pub fn read_dir_cstrs(
    dir: BorrowedFd<'_>,
    buf: &mut [u8],
    mut visit: impl FnMut(&CStr, u8),
) -> io::Result<()> {
    if buf.len() < DIRENT_NAME_OFFSET + 2 {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    // Clamp to `i32::MAX` so `unsigned int count` in Linux `getdents64` never truncates.
    let capacity = buf.len().min(i32::MAX as usize);

    loop {
        // SAFETY: `dir` is borrowed for this call, `buf` is a valid writable byte slice of at
        // least `capacity` bytes, and Linux `getdents64` writes at most `capacity` bytes.
        let read = unsafe {
            syscall(
                SYS_GETDENTS64,
                c_long::from(dir.as_raw_fd()),
                buf.as_mut_ptr(),
                capacity,
            )
        };

        if read < 0 {
            let error = io::Error::last_os_error();

            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }

            return Err(error);
        }

        if read == 0 {
            return Ok(());
        }

        let filled = usize::try_from(read)
            .ok()
            .filter(|&len| len <= capacity)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "invalid getdents64 count")
            })?;

        parse_dirents(&buf[..filled], &mut visit)?;
    }
}

fn parse_dirents(filled: &[u8], visit: &mut impl FnMut(&CStr, u8)) -> io::Result<()> {
    let mut offset = 0usize;

    while offset < filled.len() {
        if offset + DIRENT_NAME_OFFSET > filled.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "truncated dirent header",
            ));
        }

        let reclen = u16::from_ne_bytes([filled[offset + 16], filled[offset + 17]]) as usize;
        if reclen < DIRENT_NAME_OFFSET || offset + reclen > filled.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid dirent length",
            ));
        }

        let d_type = filled[offset + 18];
        let raw_name = &filled[offset + DIRENT_NAME_OFFSET..offset + reclen];
        let Some(nul) = raw_name.iter().position(|&byte| byte == 0) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unterminated dirent name",
            ));
        };

        let name = CStr::from_bytes_with_nul(&raw_name[..=nul])
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid dirent name"))?;
        let bytes = name.to_bytes();

        if bytes != b"." && bytes != b".." {
            visit(name, d_type);
        }

        offset += reclen;
    }

    Ok(())
}

#[cfg(test)]
mod tests;
