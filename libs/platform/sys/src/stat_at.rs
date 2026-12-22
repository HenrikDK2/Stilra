//! `statx` of an open file, or of a name in an open directory: at most one name lookup instead
//! of a walk of the full path.

use std::{
    ffi::{CStr, CString, OsStr, c_char},
    io,
    mem::MaybeUninit,
    os::{fd::AsRawFd, fd::BorrowedFd, unix::ffi::OsStrExt},
};

use crate::syscall::check;

const AT_SYMLINK_NOFOLLOW: i32 = 0x100;
const AT_EMPTY_PATH: i32 = 0x1000;
const STATX_TYPE: u32 = 1;
const STATX_MTIME: u32 = 0x40;
const STATX_SIZE: u32 = 0x200;

// Linux `struct statx`: fixed layout on every architecture.
#[repr(C)]
struct RawStatx {
    mask: u32,
    block_size: u32,
    attributes: u64,
    links: u32,
    uid: u32,
    gid: u32,
    mode: u16,
    spare: u16,
    inode: u64,
    size: u64,
    blocks: u64,
    attributes_mask: u64,
    times: [u64; 8], // atime, btime, ctime, mtime as {i64 sec, u32 nsec, i32 spare}
    rest: [u64; 16],
}

unsafe extern "C" {
    fn statx(dir: i32, name: *const c_char, flags: i32, mask: u32, out: *mut RawStatx) -> i32;
}

/// Type bits, size and modification time of one entry, symbolic links not followed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stat {
    /// `st_mode` file type and permission bits.
    pub mode: u32,
    pub size: u64,
    /// Whole seconds since the Unix epoch.
    pub modified: i64,
}

impl Stat {
    const TYPE_MASK: u32 = 0o170000;

    pub fn is_directory(&self) -> bool {
        self.mode & Self::TYPE_MASK == 0o040000
    }

    pub fn is_symlink(&self) -> bool {
        self.mode & Self::TYPE_MASK == 0o120000
    }

    pub fn is_file(&self) -> bool {
        self.mode & Self::TYPE_MASK == 0o100000
    }
}

/// Stats the direct child `name` of `directory` without following a final symlink.
///
/// ```no_run
/// use std::os::fd::AsFd;
/// let dir = std::fs::File::open("/tmp")?;
/// let stat = stilra_sys::stat_at::stat_at(dir.as_fd(), "x".as_ref())?;
/// println!("{}", stat.size);
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn stat_at(directory: BorrowedFd<'_>, name: &OsStr) -> io::Result<Stat> {
    let name = CString::new(name.as_bytes())?;

    stat(directory, &name, AT_SYMLINK_NOFOLLOW)
}

/// Stats the open file itself, whatever became of its name.
pub fn stat_open(file: BorrowedFd<'_>) -> io::Result<Stat> {
    stat(file, c"", AT_EMPTY_PATH)
}

fn stat(descriptor: BorrowedFd<'_>, name: &CStr, flags: i32) -> io::Result<Stat> {
    let mut out = MaybeUninit::<RawStatx>::zeroed();

    // SAFETY: name is NUL terminated, out has the size of struct statx, fd is borrowed.
    unsafe {
        check(statx(
            descriptor.as_raw_fd(),
            name.as_ptr(),
            flags,
            STATX_TYPE | STATX_SIZE | STATX_MTIME,
            out.as_mut_ptr(),
        ))?;
    }

    // SAFETY: the kernel filled the structure; all fields accept any bit pattern.
    let out = unsafe { out.assume_init() };

    Ok(Stat {
        mode: u32::from(out.mode),
        size: out.size,
        modified: out.times[6] as i64,
    })
}

#[test]
fn matches_std_for_files_and_links() {
    use std::{fs, os::fd::AsFd, os::unix::fs::symlink};
    let dir = std::env::temp_dir().join(format!("stat-at-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("f"), b"abc").unwrap();
    symlink("f", dir.join("l")).unwrap();
    let handle = fs::File::open(&dir).unwrap();
    let file = stat_at(handle.as_fd(), "f".as_ref()).unwrap();
    let link = stat_at(handle.as_fd(), "l".as_ref()).unwrap();
    let want = fs::symlink_metadata(dir.join("f")).unwrap();
    assert!(file.is_file() && file.size == 3);
    assert!(link.is_symlink());
    let open = fs::File::open(dir.join("f")).unwrap();
    assert_eq!(stat_open(open.as_fd()).unwrap(), file);
    assert!(stat_open(handle.as_fd()).unwrap().is_directory());
    assert_eq!(
        u64::try_from(file.modified).unwrap(),
        std::os::unix::fs::MetadataExt::mtime(&want) as u64
    );
    assert!(stat_at(handle.as_fd(), "missing".as_ref()).is_err());
    fs::remove_dir_all(dir).unwrap();
}
