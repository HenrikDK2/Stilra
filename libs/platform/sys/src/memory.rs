//! Anonymous memory files, read-only client mappings and sealed output buffers.

use crate::syscall::{
    F_ADD_SEALS, F_GETFL, F_SEAL_FUTURE_WRITE, F_SEAL_GROW, F_SEAL_SEAL, F_SEAL_SHRINK,
    F_SEAL_WRITE, IoVec, MAP_FAILED, MAP_SHARED, PROT_READ, PROT_WRITE, fcntl, mmap, munmap,
};

use std::{
    ffi::c_void,
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd, RawFd},
};

unsafe extern "C" {
    fn memfd_create(name: *const i8, flags: u32) -> i32;
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
    fn getpagesize() -> i32;
    #[cfg(target_env = "gnu")]
    fn malloc_trim(pad: usize) -> i32;
}

/// Ask the allocator to release unused heap pages before a long idle period.
///
/// ```
/// stilra_sys::memory::release_unused_heap();
/// ```
pub fn release_unused_heap() {
    #[cfg(target_env = "gnu")]
    // SAFETY: malloc_trim is thread-safe and zero is a valid padding size.
    unsafe {
        malloc_trim(0);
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
    // SAFETY: name is NUL terminated; successful call returns a fresh fd.
    unsafe {
        let fd = memfd_create(c"wm".as_ptr(), MFD_CLOEXEC | MFD_ALLOW_SEALING);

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

/// A read-only mapping. Never expose references into client-writable memory.
///
/// Another process may write or truncate the file behind the mapping, so the
/// bytes are only accessed through raw pointers or the kernel.
pub struct Mapping {
    /// Start address of the mapping.
    base: usize,
    /// Mapped length in bytes.
    len: usize,
}

impl Mapping {
    pub fn new(fd: impl AsFd, len: usize) -> io::Result<Self> {
        map_shared(fd.as_fd().as_raw_fd(), len, PROT_READ)
    }

    /// Mapped bytes, including any pages that have yet to become resident.
    pub fn mapped_bytes(&self) -> usize {
        self.len
    }

    /// Drop local page-table entries after importing a complete client image.
    /// The shared file retains its contents for subsequent commits and other readers.
    pub fn discard_resident_pages(&self) {
        // SAFETY: this live mapping owns the page-aligned address and length.
        unsafe { madvise(self.base as *mut c_void, self.len, MADV_DONTNEED) };
    }

    /// Discard this process's full pages inside a shared image's byte range.
    /// Boundary pages can also hold pixels from a different image in the pool.
    pub fn discard_image_pages(&self, offset: usize, len: usize) {
        let Some(end) = offset.checked_add(len).filter(|end| *end <= self.len) else {
            return;
        };

        // SAFETY: Linux getpagesize has no preconditions and returns a positive size.
        let page = unsafe { getpagesize() } as usize;
        let start = offset.div_ceil(page) * page;
        let end = end / page * page;

        if start < end {
            // SAFETY: the aligned range lies within this live shared mapping.
            unsafe {
                madvise(
                    (self.base + start) as *mut c_void,
                    end - start,
                    MADV_DONTNEED,
                )
            };
        }
    }

    /// Copy `rows` rows of `width` bytes from `offset` in the mapping into `dst`.
    ///
    /// Returns false when either rectangle does not fit or the kernel copies
    /// fewer bytes. The kernel-mediated copy also handles pools truncated by
    /// another process without SIGBUS.
    #[expect(
        clippy::too_many_arguments,
        reason = "public API shared with the compositor's shm and dma-buf import paths"
    )]
    pub fn copy_rows(
        &self,
        offset: usize,
        src_stride: usize,
        dst: &mut [u8],
        dst_stride: usize,
        width: usize,
        rows: usize,
    ) -> bool {
        if rows == 0 || width == 0 {
            return true;
        }

        let source_end =
            rectangle_span(rows, src_stride, width).and_then(|span| offset.checked_add(span));
        if source_end.is_none_or(|end| end > self.len) {
            eprintln!(
                "SHM source out of range: pool={} offset={offset} \
                 stride={src_stride} width={width} rows={rows}",
                self.len
            );
            return false;
        }

        let target_span = rectangle_span(rows, dst_stride, width);

        if target_span.is_none_or(|span| span > dst.len()) {
            eprintln!(
                "SHM destination too small: len={} stride={dst_stride} width={width} rows={rows}",
                dst.len()
            );
            return false;
        }

        // A packed rectangle is one vector. Pin our writable destination pages;
        // the kernel's ordinary user copy reads the potentially truncated source.
        let (width, rows) = if src_stride == width && dst_stride == width {
            (width * rows, 1)
        } else {
            (width, rows)
        };

        let mut target = [IoVec::default(); ROWS_PER_COPY];
        let mut source = target;

        for first in (0..rows).step_by(target.len()) {
            let count = target.len().min(rows - first);

            for j in 0..count {
                let row = first + j;
                target[j] = IoVec {
                    ptr: dst.as_mut_ptr().wrapping_add(row * dst_stride).cast(),
                    len: width,
                };
                source[j] = IoVec {
                    ptr: (self.base + offset + row * src_stride) as *mut _,
                    len: width,
                };
            }

            // SAFETY: checked spans cover all iovecs. Only the kernel accesses the foreign bytes.
            // dst remains exclusively borrowed and both arrays live until the call returns.
            if !unsafe { scatter::copy_vectors(&source[..count], &target[..count], width * count) }
            {
                return false;
            }
        }

        true
    }
}

/// Bytes from the first byte of the first row to the last byte of the last row.
fn rectangle_span(rows: usize, stride: usize, width: usize) -> Option<usize> {
    (rows - 1).checked_mul(stride)?.checked_add(width)
}

/// Map `len` bytes of `fd` shared at a kernel-chosen address.
fn map_shared(fd: RawFd, len: usize, protection: i32) -> io::Result<Mapping> {
    // SAFETY: kernel chooses address, verifies fd and length. No Rust references are formed.
    let ptr = unsafe { mmap(std::ptr::null_mut(), len, protection, MAP_SHARED, fd, 0) };

    if ptr.addr() == MAP_FAILED {
        return Err(io::Error::last_os_error());
    }

    Ok(Mapping {
        base: ptr as usize,
        len,
    })
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: this object uniquely owns this entire mmap range.
        unsafe {
            munmap(self.base as *mut _, self.len);
        }
    }
}

/// Size-sealed output mapping. Operations expose no borrowed pixels.
///
/// The sealed size keeps every checked offset inside the mapping even when a
/// peer holds the file.
pub struct OutputMemory(Mapping);

impl OutputMemory {
    /// Create a buffer peers can map read-only: future writes are sealed too.
    pub fn new(len: usize) -> io::Result<(Self, File)> {
        Self::create(len, FIXED_SIZE_SEALS | F_SEAL_FUTURE_WRITE)
    }

    /// libwayland-server maps wl_shm pools read-write, even for XRGB backgrounds.
    pub fn wayland_pool(len: usize) -> io::Result<(Self, File)> {
        Self::create(len, FIXED_SIZE_SEALS)
    }

    fn create(len: usize, seals: i32) -> io::Result<(Self, File)> {
        let file = anonymous_file()?;
        file.set_len(len as u64)?;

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

mod blend;
mod fade;
mod opaque;
mod pixels;
mod scatter;

pub use blend::blend_argb;
pub use opaque::copy_opaque;
pub use pixels::{PixelLease, PixelMemory};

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
