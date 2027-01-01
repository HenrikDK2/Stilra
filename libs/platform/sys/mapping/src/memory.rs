//! Anonymous memory files, read-only client mappings and sealed output buffers.

use crate::syscall::{
    F_ADD_SEALS, F_GETFL, F_SEAL_FUTURE_WRITE, F_SEAL_GROW, F_SEAL_SEAL, F_SEAL_SHRINK,
    F_SEAL_WRITE, IoVec, MAP_FAILED, MAP_SHARED, PROT_READ, PROT_WRITE, fcntl, mmap, munmap,
};

use std::{
    ffi::c_void,
    fs::File,
    io,
    os::fd::{AsRawFd, FromRawFd},
};

unsafe extern "C" {
    fn memfd_create(name: *const i8, flags: u32) -> i32;
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
    #[cfg(target_env = "gnu")]
    fn malloc_trim(pad: usize) -> i32;
    #[cfg(target_env = "gnu")]
    fn mallopt(param: i32, value: i32) -> i32;
}

/// `M_ARENA_MAX` from `<malloc.h>`.
#[cfg(target_env = "gnu")]
const M_ARENA_MAX: i32 = -8;

/// Ask the allocator to release unused heap pages before a long idle period.
///
/// ```
/// stilra_sys_mapping::memory::release_unused_heap();
/// ```
pub fn release_unused_heap() {
    #[cfg(target_env = "gnu")]
    // SAFETY: malloc_trim is thread-safe and zero is a valid padding size.
    unsafe {
        malloc_trim(0);
    }
}

/// Cap glibc malloc arenas at `max` (clamped to `1..=64`) to limit per-thread heap slack.
///
/// Returns whether the allocator accepted the parameter (`false` on non-glibc targets).
///
/// ```
/// let _ = stilra_sys_mapping::memory::limit_malloc_arenas(2);
/// ```
pub fn limit_malloc_arenas(max: i32) -> bool {
    // PERF: Cap glibc malloc arenas so short-lived or idle worker threads do not
    // retain separate multi-MiB arenas in RSS.
    #[cfg(target_env = "gnu")]
    // SAFETY: mallopt only stores an allocator parameter; the clamped value is valid.
    unsafe {
        mallopt(M_ARENA_MAX, max.clamp(1, 64)) != 0
    }

    #[cfg(not(target_env = "gnu"))]
    {
        let _ = max;
        false
    }
}

/// `MFD_CLOEXEC` from `<linux/memfd.h>`.
const MFD_CLOEXEC: u32 = 0x0001;

/// `MFD_ALLOW_SEALING` from `<linux/memfd.h>`.
const MFD_ALLOW_SEALING: u32 = 0x0002;

/// Seals that freeze both the size and the contents of a memfd.
const IMMUTABLE_SEALS: i32 = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE;

/// Seals that freeze the size of a memfd.
const FIXED_SIZE_SEALS: i32 = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW;

/// Most rows handed to the kernel in one `process_vm_writev` call.
const ROWS_PER_COPY: usize = 32;

/// `MADV_DONTNEED` from `<asm-generic/mman-common.h>`.
const MADV_DONTNEED: i32 = 4;

/// Create a close-on-exec memfd that accepts seals.
pub fn anonymous_file() -> io::Result<File> {
    anonymous_file_named(c"stilra:wm")
}

/// Like [`anonymous_file`]; `smaps` shows mappings of it as `/memfd:<name>`. Use
/// `c"stilra:<owner>"` names.
pub fn anonymous_file_named(name: &std::ffi::CStr) -> io::Result<File> {
    // SAFETY: name is NUL terminated; successful call returns a fresh fd.
    unsafe {
        let fd = memfd_create(name.as_ptr(), MFD_CLOEXEC | MFD_ALLOW_SEALING);

        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(File::from_raw_fd(fd))
        }
    }
}

/// Freeze the size and contents of a memfd.
pub fn seal(file: &File) -> io::Result<()> {
    add_seals(file, IMMUTABLE_SEALS)
}

fn add_seals(file: &File, seals: i32) -> io::Result<()> {
    // SAFETY: F_ADD_SEALS takes an integer mask; the file descriptor remains live.
    if unsafe { fcntl(file.as_raw_fd(), F_ADD_SEALS, seals) } < 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(())
}

/// Seal a memfd against shrinking, growing and further seals; contents stay writable.
///
/// Peers that receive the descriptor can map it without risking SIGBUS, and
/// cannot add a write seal that would stop the owner's writes.
pub fn seal_size(file: &File) -> io::Result<()> {
    add_seals(file, FIXED_SIZE_SEALS)
}

/// `F_GET_SEALS` from `<linux/fcntl.h>`.
const F_GET_SEALS: i32 = 1034;

/// `O_ACCMODE` from `<asm-generic/fcntl.h>`: mask of the access mode bits.
const O_ACCMODE: i32 = 3;

/// `O_RDWR` from `<asm-generic/fcntl.h>`.
const O_RDWR: i32 = 2;

/// Seals that keep a pool from shrinking under a peer's mapping.
const STABLE_SIZE_SEALS: i32 = F_SEAL_SEAL | F_SEAL_SHRINK;

/// Seals that would stop the owner from writing the pool.
const WRITE_SEALS: i32 = F_SEAL_WRITE | F_SEAL_FUTURE_WRITE;

/// A host may map a wl_shm pool read-write long after the fd was sent.
pub fn shareable_pool(file: &File, end: usize) -> bool {
    // SAFETY: both queries take a live descriptor and no pointer arguments.
    let (flags, seals) = unsafe {
        (
            fcntl(file.as_raw_fd(), F_GETFL),
            fcntl(file.as_raw_fd(), F_GET_SEALS),
        )
    };

    flags >= 0
        && flags & O_ACCMODE == O_RDWR
        && seals >= 0
        && seals & STABLE_SIZE_SEALS == STABLE_SIZE_SEALS
        && seals & WRITE_SEALS == 0
        && file.metadata().is_ok_and(|m| m.len() >= end as u64)
}

/// Size-sealed output mapping. Operations expose no borrowed pixels.
///
/// The sealed size keeps every checked offset inside the mapping even when a
/// peer holds the file.
pub struct OutputMemory(Mapping);

impl OutputMemory {
    /// Create a buffer peers can map read-only: future writes are sealed too.
    pub fn new(len: usize) -> io::Result<(Self, File)> {
        Self::create(len, len, FIXED_SIZE_SEALS | F_SEAL_FUTURE_WRITE)
    }

    /// libwayland-server maps wl_shm pools read-write. The memfd length rounds up to
    /// whole pages for `udmabuf_create`; the mapping keeps logical `len` for bounds checks.
    pub fn wayland_pool(len: usize) -> io::Result<(Self, File)> {
        let file_len = len
            .checked_next_multiple_of(4096)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "pool size overflow"))?;
        Self::create(len, file_len, FIXED_SIZE_SEALS)
    }

    fn create(len: usize, file_len: usize, seals: i32) -> io::Result<(Self, File)> {
        let file = anonymous_file()?;
        file.set_len(file_len as u64)?;

        // Map before sealing: F_SEAL_FUTURE_WRITE refuses new writable mappings.
        let mapping = Self(map_shared(file.as_raw_fd(), len, PROT_READ | PROT_WRITE)?);

        // SHRINK and GROW seal the extent before publication.
        add_seals(&file, seals)?;

        Ok((mapping, file))
    }

    /// Fill a run of XRGB or ARGB pixels without allocating a source buffer.
    pub fn fill_pixels(&mut self, offset: usize, count: usize, color: u32) {
        assert!(
            offset
                .checked_add(count)
                .is_some_and(|end| end <= self.0.len / 4)
        );

        // SAFETY: mmap aligns the base, and the checked range lies within the sealed
        // writable mapping. Raw writes never borrow memory shared with a peer.
        unsafe {
            let start = (self.0.base as *mut u32).add(offset);

            if color == 0 {
                start.write_bytes(0, count);
            } else {
                for index in 0..count {
                    start.add(index).write(color);
                }
            }
        }
    }

    /// Store `pixels` starting at pixel index `offset`. Panics when out of range.
    pub fn copy_pixels(&mut self, offset: usize, pixels: &[u32]) {
        assert!(
            offset
                .checked_add(pixels.len())
                .is_some_and(|end| end <= self.0.len / 4)
        );

        // SAFETY: bounds were checked against the sealed extent. The source cannot alias
        // this mapping through this API. No Rust references to peer-writable memory exist.
        unsafe {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                (self.0.base as *mut u32).add(offset),
                pixels.len(),
            )
        };
    }

    /// Moves pixels within the mapping, including overlapping ranges.
    pub fn move_pixels(&mut self, source: usize, target: usize, count: usize) {
        let length = self.0.len / 4;
        assert!(source.checked_add(count).is_some_and(|end| end <= length));
        assert!(target.checked_add(count).is_some_and(|end| end <= length));

        // SAFETY: both ranges fit the aligned, size-sealed mapping. The raw copy
        // supports overlap, and never creates references into peer-writable memory.
        unsafe {
            let base = self.0.base as *mut u32;
            std::ptr::copy(base.add(source), base.add(target), count);
        }
    }

    /// Copies pixels from another owned mapping without exposing the source.
    pub fn copy_from(&mut self, target: usize, source: &Self, offset: usize, count: usize) {
        assert!(
            target
                .checked_add(count)
                .is_some_and(|end| end <= self.0.len / 4)
        );
        assert!(
            offset
                .checked_add(count)
                .is_some_and(|end| end <= source.0.len / 4)
        );

        // SAFETY: the two owned mappings are disjoint, aligned and size-sealed.
        // Both ranges were checked, and no references into shared memory are created.
        unsafe {
            let from = (source.0.base as *const u32).add(offset);
            let to = (self.0.base as *mut u32).add(target);
            std::ptr::copy_nonoverlapping(from, to, count);
        }
    }

    /// Store `bytes` starting at byte `offset`.
    pub fn copy(&mut self, offset: usize, bytes: &[u8]) -> io::Result<()> {
        if offset
            .checked_add(bytes.len())
            .is_none_or(|end| end > self.0.len)
        {
            return Err(io::Error::other("output copy out of range"));
        }

        // SAFETY: mapping is live, writable and size-sealed. No references into it are exposed.
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                (self.0.base + offset) as *mut u8,
                bytes.len(),
            )
        };

        Ok(())
    }
}

#[cfg(test)]
mod cached_read_tests;
mod fade;
mod guarded;
mod heap;
mod mapping;
mod pixels;
#[cfg(feature = "test-switches")]
mod portable;
mod resident;
mod scatter;
#[cfg(test)]
mod wayland_pool_tests;

pub use heap::tune_heap;
pub use mapping::file_system;
#[cfg(feature = "test-switches")]
pub use mapping::isolate_pool_reads;
pub(crate) use mapping::size_sealed;
pub use mapping::{Mapping, mappable_pool_file, take_pool_read};
use mapping::{map_shared, rectangle_span};
pub use pixels::{
    PixelLease, PixelMemory, PixelPin, PixelRead, orphaned_pixel_bytes, page_size,
    pixel_lease_waits,
};

/// View initialized packed pixel words in native byte order.
#[cfg(target_endian = "little")]
pub fn pixel_bytes(words: &[u32]) -> &[u8] {
    // SAFETY: u32 has no padding. The shared byte slice covers the same
    // initialized memory and does not outlive the borrowed words.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), std::mem::size_of_val(words)) }
}

/// View initialized packed pixel words as writable bytes in native byte order.
#[cfg(target_endian = "little")]
pub fn pixel_bytes_mut(words: &mut [u32]) -> &mut [u8] {
    // SAFETY: u32 has no padding and all byte patterns are valid. The slice
    // has exclusive access to precisely the memory in the borrowed words.
    unsafe {
        std::slice::from_raw_parts_mut(words.as_mut_ptr().cast(), std::mem::size_of_val(words))
    }
}
