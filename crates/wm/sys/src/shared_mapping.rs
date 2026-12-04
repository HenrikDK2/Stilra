//! Shared mapping of a memfd or shm descriptor between processes.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd},
    ptr,
};

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;

unsafe extern "C" {
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: i32,
        flags: i32,
        fd: i32,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(address: *mut c_void, length: usize) -> i32;
    fn fstat(fd: i32, status: *mut FileStatus) -> i32;
}

/// Linux x86_64 `struct stat`; only `size` is read.
#[repr(C)]
#[derive(Default)]
struct FileStatus {
    device: u64,
    inode: u64,
    links: u64,
    mode: u32,
    uid: u32,
    gid: u32,
    padding: i32,
    rdev: u64,
    size: i64,
    block_size: i64,
    blocks: i64,
    times: [i64; 6],
    reserved: [i64; 3],
}

const _: () = assert!(size_of::<FileStatus>() == 144);

/// `MAP_SHARED` view of the first `len` bytes of a descriptor.
///
/// Another process may change the bytes at any time, so no references into
/// the mapping are exposed; `read` and `write` copy through bounds checks.
pub struct SharedMapping {
    base: *mut c_void,
    len: usize,
    writable: bool,
}

// SAFETY: the mapping is an owned address range; every access copies bytes
// through raw pointers and forms no references.
unsafe impl Send for SharedMapping {}

// SAFETY: as above; concurrent copies race only on bytes the peer may also write.
unsafe impl Sync for SharedMapping {}

impl SharedMapping {
    pub fn read_write(fd: impl AsFd, len: usize) -> io::Result<Self> {
        Self::map(fd, len, true)
    }

    pub fn read_only(fd: impl AsFd, len: usize) -> io::Result<Self> {
        Self::map(fd, len, false)
    }

    fn map(fd: impl AsFd, len: usize, writable: bool) -> io::Result<Self> {
        let raw_fd = fd.as_fd().as_raw_fd();

        if len == 0 || len > isize::MAX as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "mapping length must be nonzero",
            ));
        }

        require_backing(raw_fd, len)?;

        let protection = if writable {
            PROT_READ | PROT_WRITE
        } else {
            PROT_READ
        };
        // SAFETY: kernel picks the address; descriptor and length are
        // validated by the call and the backing size check above.
        let base = unsafe { mmap(ptr::null_mut(), len, protection, MAP_SHARED, raw_fd, 0) };

        if base as isize == -1 {
            return Err(io::Error::last_os_error());
        }

        Ok(Self {
            base,
            len,
            writable,
        })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// Copy `destination.len()` bytes starting at `offset` out of the mapping.
    pub fn read(&self, offset: usize, destination: &mut [u8]) -> io::Result<()> {
        self.check_range(offset, destination.len())?;

        // SAFETY: the range is inside the live mapping and the destination
        // is a distinct Rust buffer.
        unsafe {
            ptr::copy_nonoverlapping(
                self.base.cast::<u8>().add(offset),
                destination.as_mut_ptr(),
                destination.len(),
            );
        }

        Ok(())
    }

    /// Copy `source` into the mapping at `offset`.
    pub fn write(&self, offset: usize, source: &[u8]) -> io::Result<()> {
        if !self.writable {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "mapping is read-only",
            ));
        }

        self.check_range(offset, source.len())?;

        // SAFETY: the range is inside the live writable mapping and the
        // source is a distinct Rust buffer.
        unsafe {
            ptr::copy_nonoverlapping(
                source.as_ptr(),
                self.base.cast::<u8>().add(offset),
                source.len(),
            );
        }

        Ok(())
    }

    fn check_range(&self, offset: usize, length: usize) -> io::Result<()> {
        match offset.checked_add(length) {
            Some(end) if end <= self.len => Ok(()),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "range outside mapping",
            )),
        }
    }
}

/// Refuse a mapping longer than its backing file; touching the excess is SIGBUS.
fn require_backing(raw_fd: i32, len: usize) -> io::Result<()> {
    let mut status = FileStatus::default();

    // SAFETY: status is live writable storage of the kernel's stat layout.
    if unsafe { fstat(raw_fd, &mut status) } < 0 {
        return Err(io::Error::last_os_error());
    }

    if (status.size as u64) < len as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "mapping longer than backing file",
        ));
    }

    Ok(())
}

impl Drop for SharedMapping {
    fn drop(&mut self) {
        // SAFETY: this object uniquely owns this entire mmap range.
        unsafe {
            munmap(self.base, self.len);
        }
    }
}
