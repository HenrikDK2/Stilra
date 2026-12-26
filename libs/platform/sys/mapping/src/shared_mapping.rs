//! Shared mapping of a memfd or shm descriptor between processes.
use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd},
    ptr,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence},
};

pub use crate::fault_guard::FaultGuard;

const PROT_READ: i32 = 1;
const PROT_WRITE: i32 = 2;
const MAP_SHARED: i32 = 1;

/// `MADV_DONTNEED` from `<asm-generic/mman-common.h>`.
const MADV_DONTNEED: i32 = 4;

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
    fn madvise(address: *mut c_void, length: usize, advice: i32) -> i32;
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
/// Another process may change the bytes at any time, so no plain references
/// into the mapping are exposed: `read` and `write` copy through bounds
/// checks, and word accessors use atomics at checked, aligned offsets.
///
/// A peer may also shrink an unsealed file, after which touching the lost pages
/// raises SIGBUS. Unless the file carries `F_SEAL_SHRINK`, every access runs under a
/// [`FaultGuard`] that swaps the mapping for zero pages; the access and every later
/// one then fail with "shared mapping truncated" instead of killing the process.
pub struct SharedMapping {
    base: *mut c_void,
    len: usize,
    writable: bool,
    /// The file is sealed against shrinking and covers the whole mapping.
    sealed: bool,
    /// A guarded access faulted: the mapping now holds private zero pages.
    faulted: AtomicBool,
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
            sealed: crate::memory::size_sealed(fd.as_fd(), len),
            faulted: AtomicBool::new(false),
        })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    /// Drop this process's page-table entries for the whole mapping.
    ///
    /// The file keeps its bytes for the peer and for later reads and writes
    /// here, which fault the pages in again; only this process's resident
    /// share (its PSS) shrinks.
    pub fn discard_resident_pages(&self) {
        // SAFETY: this live mapping owns the page-aligned base and the length;
        // DONTNEED on a shared file mapping only unmaps pages from this process.
        unsafe { madvise(self.base, self.len, MADV_DONTNEED) };
    }

    /// Make writes survive a peer shrinking the file until the guard ends.
    ///
    /// Map an unsealed peer pool, open a guard around each batch of writes and
    /// drop the mapping when [`FaultGuard::finish`] reports a truncation. A fault
    /// under this guard also fails every later access to the mapping.
    pub fn guard(&self) -> io::Result<FaultGuard<'_>> {
        FaultGuard::with_fault(self.base, self.len, &self.faulted)
    }

    /// Run one access to the mapping. Sealed files cannot shrink; otherwise the access
    /// runs under a guard, and a truncation before or during it is an error, never
    /// SIGBUS and never the replacement zero pages passed off as the peer's bytes.
    fn access<T>(&self, touch: impl FnOnce() -> T) -> io::Result<T> {
        if self.faulted.load(Ordering::Acquire) {
            return Err(truncated());
        }

        if self.sealed {
            return Ok(touch());
        }

        let guard = FaultGuard::with_fault(self.base, self.len, &self.faulted)?;
        let value = touch();

        guard.finish().map_err(|_| truncated())?;

        if self.faulted.load(Ordering::Acquire) {
            return Err(truncated());
        }

        Ok(value)
    }

    /// Copy `destination.len()` bytes starting at `offset` out of the mapping.
    pub fn read(&self, offset: usize, destination: &mut [u8]) -> io::Result<()> {
        self.check_range(offset, destination.len())?;

        // SAFETY: the range is inside the live mapping and the destination
        // is a distinct Rust buffer. `access` keeps a truncation from faulting.
        self.access(|| unsafe {
            ptr::copy_nonoverlapping(
                self.base.cast::<u8>().add(offset),
                destination.as_mut_ptr(),
                destination.len(),
            );
        })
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
        // source is a distinct Rust buffer. `access` keeps a truncation from faulting.
        self.access(|| unsafe {
            ptr::copy_nonoverlapping(
                source.as_ptr(),
                self.base.cast::<u8>().add(offset),
                source.len(),
            );
        })
    }

    /// Atomically loads the `u32` at `offset` (acquire). A relaxed load
    /// plus an acquire fence: std allows only relaxed loads on read-only
    /// memory, and the fence keeps acquire ordering.
    pub fn load_u32(&self, offset: usize) -> io::Result<u32> {
        let word = self.atomic_u32(offset, false)?;
        let value = self.access(|| word.load(Ordering::Relaxed))?;

        fence(Ordering::Acquire);

        Ok(value)
    }

    /// Atomically stores `value` at `offset` (release).
    pub fn store_u32(&self, offset: usize, value: u32) -> io::Result<()> {
        let word = self.atomic_u32(offset, true)?;
        self.access(|| word.store(value, Ordering::Release))
    }

    /// Atomically loads the `u64` at `offset` (acquire), as
    /// [`load_u32`](Self::load_u32).
    pub fn load_u64(&self, offset: usize) -> io::Result<u64> {
        let word = self.atomic_u64(offset, false)?;
        let value = self.access(|| word.load(Ordering::Relaxed))?;

        fence(Ordering::Acquire);

        Ok(value)
    }

    /// Atomically stores `value` at `offset` (release).
    pub fn store_u64(&self, offset: usize, value: u64) -> io::Result<()> {
        let word = self.atomic_u64(offset, true)?;
        self.access(|| word.store(value, Ordering::Release))
    }

    /// Replaces the `u32` at `offset` with `new` if it equals `current`;
    /// returns whether it did.
    pub fn compare_exchange_u32(&self, offset: usize, current: u32, new: u32) -> io::Result<bool> {
        let word = self.atomic_u32(offset, true)?;

        self.access(|| {
            word.compare_exchange(current, new, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        })
    }

    /// Replaces the `u32` at `offset` and returns the old value.
    pub fn swap_u32(&self, offset: usize, value: u32) -> io::Result<u32> {
        let word = self.atomic_u32(offset, true)?;
        self.access(|| word.swap(value, Ordering::AcqRel))
    }

    /// Subtracts `value` (wrapping) from the `u32` at `offset` and returns
    /// the old value.
    pub fn fetch_sub_u32(&self, offset: usize, value: u32) -> io::Result<u32> {
        let word = self.atomic_u32(offset, true)?;
        self.access(|| word.fetch_sub(value, Ordering::AcqRel))
    }

    fn atomic_u32(&self, offset: usize, write: bool) -> io::Result<&AtomicU32> {
        let address = self.word_address(offset, size_of::<u32>(), write)?;

        // SAFETY: `word_address` checked that the word lies inside the live
        // mapping, is 4-byte aligned and (for writes) writable. Without
        // `write` the word may be read-only: callers then only do relaxed
        // word-sized loads, which std permits on read-only memory. The
        // mapping outlives the returned borrow of `self`. Peers only touch
        // these words with atomic operations of the same size, as the
        // shared memory protocol requires.
        Ok(unsafe { AtomicU32::from_ptr(address.cast::<u32>()) })
    }

    fn atomic_u64(&self, offset: usize, write: bool) -> io::Result<&AtomicU64> {
        let address = self.word_address(offset, size_of::<u64>(), write)?;

        // SAFETY: as in `atomic_u32`, with 8-byte bounds and alignment.
        Ok(unsafe { AtomicU64::from_ptr(address.cast::<u64>()) })
    }

    /// Address of a `size`-byte word at `offset`: inside the mapping,
    /// aligned to `size`, and writable when `write` is set.
    fn word_address(&self, offset: usize, size: usize, write: bool) -> io::Result<*mut u8> {
        if write && !self.writable {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "mapping is read-only",
            ));
        }

        self.check_range(offset, size)?;

        // SAFETY: `check_range` keeps `offset` inside the mapping.
        let address = unsafe { self.base.cast::<u8>().add(offset) };

        if !(address as usize).is_multiple_of(size) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "misaligned shared word",
            ));
        }

        Ok(address)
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

fn truncated() -> io::Error {
    io::Error::other("shared mapping truncated")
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

#[cfg(test)]
mod tests;
