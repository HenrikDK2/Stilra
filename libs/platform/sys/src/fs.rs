//! Linux filesystem space and directory operations.

use std::{
    ffi::{CString, c_char},
    fs::{self, File, OpenOptions, Permissions},
    io::{self, Read},
    mem::MaybeUninit,
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::{
            ffi::OsStrExt,
            fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
        },
    },
    path::{Component, Path},
};

use crate::syscall::{O_NONBLOCK, check};

mod at;
mod executable;
mod flush;
mod sparse;
#[cfg(test)]
mod tests;
pub(crate) use at::{RawStatx, raw_statx};
pub use at::{mount_id, unlink_at};
pub use executable::{find_executable, is_executable};
pub use flush::{FilesystemFlush, await_writeback, start_writeback};
pub use sparse::next_data;

const O_NOFOLLOW: i32 = 0o400000;
const O_NOCTTY: i32 = 0o400;
const O_DIRECTORY: i32 = 0o200000;
const O_PATH: i32 = 0o10000000;
pub const OPEN_EXCLUSIVE: i32 = 0o200;
const O_TMPFILE: i32 = 0o20200000;
const POSIX_FADV_DONTNEED: i32 = 4;

/// Open an unnamed scratch file on the given filesystem.
pub fn scratch_file(directory: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(O_TMPFILE)
        .open(directory)
}

/// Ask Linux to discard clean cached pages before reading back a write.
pub fn discard_file_cache(file: &File) -> io::Result<()> {
    // SAFETY: the live descriptor is borrowed for this call and no pointers are passed.
    let result = unsafe { posix_fadvise(file.as_raw_fd(), 0, 0, POSIX_FADV_DONTNEED) };

    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result))
    }
}

/// Open a regular file for reading. A final symlink or special file is rejected.
pub fn open_regular(path: &Path) -> io::Result<File> {
    regular_file(path, O_NOFOLLOW)
}

/// Open a user-selected file or installed asset, following symlinks.
/// Check the opened descriptor and reject non-regular files without waiting on a pipe.
/// For paths where links are forbidden, use [`open_regular`] instead.
pub fn open_regular_follow_links(path: &Path) -> io::Result<File> {
    regular_file(path, 0)
}

/// Check the type on an `O_PATH` descriptor first, so a device node or FIFO is
/// never opened for reading (a tty open could even take it as controlling terminal).
fn regular_file(path: &Path, flags: i32) -> io::Result<File> {
    let probe = OpenOptions::new()
        .read(true)
        .custom_flags(flags | O_PATH)
        .open(path)?;

    if !probe.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Not a regular file",
        ));
    }

    OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK | O_NOCTTY)
        .open(format!("/proc/self/fd/{}", probe.as_raw_fd()))
}

/// Read a user-selected file or installed asset, following symlinks.
/// Check the opened descriptor and reject growth beyond the byte limit.
/// For paths where links are forbidden, use [`open_regular`] instead.
pub fn read_regular_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let source = open_regular_follow_links(path)?;
    if source.metadata()?.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File exceeds byte limit",
        ));
    }
    read_limited(source, limit)
}

fn read_limited(mut source: impl Read, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    source.by_ref().take(limit).read_to_end(&mut bytes)?;
    if bytes.len() as u64 == limit && source.read(&mut [0])? != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "File exceeds byte limit",
        ));
    }
    Ok(bytes)
}

/// Open the directory itself, rejecting a final symlink and all other file types.
pub fn open_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(O_DIRECTORY | O_NOFOLLOW)
        .open(path)
}

/// Like [`open_directory`], but only to reach entries below it: entering a folder needs
/// search permission, not permission to list it.
pub fn open_search_directory(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(O_PATH | O_DIRECTORY | O_NOFOLLOW)
        .open(path)
}

/// Edit only the requested mode bits on the opened inode. Ignore symbolic links.
pub fn update_mode(path: &Path, mask: u32, bits: u32) -> io::Result<()> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(O_PATH | O_NOFOLLOW)
        .open(path)?;
    let metadata = file.metadata()?;

    if metadata.is_symlink() {
        return Ok(());
    }

    let mode = (metadata.mode() & 0o7777 & !mask) | (bits & mask);

    fs::set_permissions(
        format!("/proc/self/fd/{}", file.as_raw_fd()),
        Permissions::from_mode(mode),
    )
}

// glibc struct statvfs on Linux x86_64 LP64.
#[repr(C)]
struct RawSpace {
    block_size: u64,
    fragment_size: u64,
    blocks: u64,
    blocks_free: u64,
    blocks_available: u64,
    files: u64,
    files_free: u64,
    files_available: u64,
    filesystem_id: u64,
    flags: u64,
    name_max: u64,
    reserved: [i32; 6],
}

unsafe extern "C" {
    fn fnmatch(pattern: *const c_char, name: *const c_char, flags: i32) -> i32;
    fn posix_fadvise(fd: i32, offset: i64, len: i64, advice: i32) -> i32;
    #[link_name = "statvfs"]
    fn raw_statvfs(path: *const c_char, result: *mut RawSpace) -> i32;
    fn mkdirat(directory: i32, name: *const c_char, mode: u32) -> i32;
    fn faccessat(directory: i32, path: *const c_char, mode: i32, flags: i32) -> i32;
}

/// Whether this process may remove entries from `directory`, as far as its permissions and
/// its mount say. A sticky folder can still refuse entries of other users.
///
/// ```
/// assert!(stilra_sys::fs::deletable_from(&std::env::temp_dir()));
/// assert!(!stilra_sys::fs::deletable_from("/proc".as_ref()));
/// ```
pub fn deletable_from(directory: &Path) -> bool {
    const AT_FDCWD: i32 = -100;
    const AT_EACCESS: i32 = 0x200;
    const WRITE_AND_SEARCH: i32 = 2 | 1;

    CString::new(directory.as_os_str().as_bytes()).is_ok_and(|path| {
        // SAFETY: `path` is a NUL-terminated string that lives through the call.
        unsafe { faccessat(AT_FDCWD, path.as_ptr(), WRITE_AND_SEARCH, AT_EACCESS) == 0 }
    })
}

/// Matches one filename against a shell glob using the system matcher.
pub fn filename_matches(pattern: &str, name: &std::ffi::OsStr) -> bool {
    let (Ok(pattern), Ok(name)) = (CString::new(pattern), CString::new(name.as_bytes())) else {
        return false;
    };

    // SAFETY: Both pointers refer to NUL-terminated strings for the duration of this call.
    unsafe { fnmatch(pattern.as_ptr(), name.as_ptr(), 0) == 0 }
}

/// Filesystem capacity and space available to an unprivileged user, in bytes.
///
/// ```no_run
/// let space = stilra_sys::fs::statvfs(std::path::Path::new("/"))?;
/// println!("{} of {} bytes available", space.available, space.total);
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Space {
    pub total: u64,
    pub available: u64,
}

/// Reads space on the filesystem containing `path`. May block on the filesystem.
pub fn statvfs(path: &Path) -> io::Result<Space> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    let mut result = MaybeUninit::zeroed();

    // SAFETY: path is NUL terminated and result has the size and alignment of struct statvfs.
    unsafe { check(raw_statvfs(path.as_ptr(), result.as_mut_ptr()))? };

    // SAFETY: the successful call populated result, whose fields accept all bit patterns.
    let result = unsafe { result.assume_init() };

    Ok(Space {
        total: result.blocks.saturating_mul(result.fragment_size),
        available: result.blocks_available.saturating_mul(result.fragment_size),
    })
}

/// Creates one direct child of an open directory, with permissions subject to umask.
///
/// ```no_run
/// use std::{fs::File, os::fd::AsFd, path::Path};
/// let parent = File::open("/tmp")?;
/// stilra_sys::fs::create_directory_at(parent.as_fd(), Path::new("example"), 0o700)?;
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn create_directory_at(directory: BorrowedFd<'_>, name: &Path, mode: u32) -> io::Result<()> {
    let mut components = name.components();

    if !matches!(components.next(), Some(Component::Normal(part)) if part == name.as_os_str()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }

    let name = CString::new(name.as_os_str().as_bytes())?;

    // SAFETY: directory is borrowed for the call and name points to a NUL-terminated string.
    unsafe { check(mkdirat(directory.as_raw_fd(), name.as_ptr(), mode))? };

    Ok(())
}

#[test]
fn growing_reads_stop_after_the_first_excess_byte() {
    let mut source = &b"abcdefghij"[..];
    assert_eq!(
        read_limited(&mut source, 4).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(source, b"fghij");
    assert_eq!(read_limited(source, 5).unwrap(), b"fghij");
}

#[test]
fn regular_file_openers_preserve_their_link_policy() {
    use std::os::unix::fs::symlink;

    let root = std::env::temp_dir().join(format!(
        "stilra-regular-{}-{}",
        std::process::id(),
        crate::time::monotonic_ns()
    ));
    fs::create_dir(&root).unwrap();
    let source = root.join("source");
    let link = root.join("link");
    fs::write(&source, b"asset").unwrap();
    symlink(&source, &link).unwrap();
    let followed = open_regular_follow_links(&link).unwrap();
    let strict_rejected = open_regular(&link).is_err();
    let directory_rejected = open_regular_follow_links(&root).is_err();
    fs::remove_dir_all(root).unwrap();

    assert_eq!(followed.metadata().unwrap().len(), 5);
    assert!(strict_rejected);
    assert!(directory_rejected);
}
