use crate::syscall::{
    F_ADD_SEALS, F_SEAL_FUTURE_WRITE, F_SEAL_GROW, F_SEAL_SEAL, F_SEAL_SHRINK, F_SEAL_WRITE, IoVec,
    MAP_FAILED, MAP_SHARED, PROT_READ, PROT_WRITE, fcntl, mmap, munmap,
};

use std::{
    ffi::c_void,
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, FromRawFd},
};

unsafe extern "C" {
    fn memfd_create(name: *const i8, flags: u32) -> i32;
    fn madvise(addr: *mut c_void, len: usize, advice: i32) -> i32;
    fn process_vm_writev(
        pid: i32,
        local: *const IoVec,
        n: usize,
        remote: *const IoVec,
        m: usize,
        flags: usize,
    ) -> isize;
}

pub fn anonymous_file() -> io::Result<File> {
    // SAFETY: name is NUL terminated; successful call returns a fresh fd.
    unsafe {
        let fd = memfd_create(c"wm".as_ptr(), 3);

        if fd < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(File::from_raw_fd(fd))
        }
    }
}

/// Seals that freeze both the size and the contents of a memfd.
const IMMUTABLE_SEALS: i32 = F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_WRITE;

pub fn seal(file: &File) -> io::Result<()> {
    // SAFETY: F_ADD_SEALS takes an integer mask; the file descriptor remains live.
    if unsafe { fcntl(file.as_raw_fd(), F_ADD_SEALS, IMMUTABLE_SEALS) } < 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(())
}

/// Seal a memfd against shrinking, growing and further seals; contents stay writable.
///
/// Peers that receive the descriptor can map it without risking SIGBUS, and
/// cannot add a write seal that would stop the owner's writes.
pub fn seal_size(file: &File) -> io::Result<()> {
    const SIZE_SEALS: i32 = 0x01 | 0x02 | 0x04; // F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW

    // SAFETY: F_ADD_SEALS takes an integer mask; the file descriptor remains live.
    if unsafe { fcntl(file.as_raw_fd(), 1033, SIZE_SEALS) } < 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(())
}

/// A host may map a wl_shm pool read-write long after the fd was sent.
pub fn shareable_pool(file: &File, end: usize) -> bool {
    const F_GETFL: i32 = 3;
    const F_GET_SEALS: i32 = 1034;
    const O_ACCMODE: i32 = 3;
    const O_RDWR: i32 = 2;
    const STABLE_SIZE: i32 = 0x01 | 0x02; // F_SEAL_SEAL | F_SEAL_SHRINK
    const WRITE_SEALS: i32 = 0x08 | 0x10; // F_SEAL_WRITE | F_SEAL_FUTURE_WRITE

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
        && seals & STABLE_SIZE == STABLE_SIZE
        && seals & WRITE_SEALS == 0
        && file.metadata().is_ok_and(|m| m.len() >= end as u64)
}

/// A read-only mapping. Never expose references into client-writable memory.
pub struct Mapping {
    base: usize,
    len: usize,
}

impl Mapping {
    pub fn new(fd: impl AsFd, len: usize) -> io::Result<Self> {
        // SAFETY: kernel chooses address, verifies fd and length. No Rust references are formed.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ,
                MAP_SHARED,
                fd.as_fd().as_raw_fd(),
                0,
            )
        };
        if ptr.addr() == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }

        Ok(Self {
            base: ptr as usize,
            len,
        })
    }

    /// Drop local page-table entries after importing a complete client image.
    /// The shared file retains its contents for subsequent commits and other readers.
    pub fn discard_resident_pages(&self) {
        const MADV_DONTNEED: i32 = 4;

        // SAFETY: this live mapping owns the page-aligned address and length.
        unsafe { madvise(self.base as *mut c_void, self.len, MADV_DONTNEED) };
    }

    /// Kernel-mediated copy also handles pools truncated by another process without SIGBUS.
    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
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

        let span = |stride: usize| (rows - 1).checked_mul(stride)?.checked_add(width);

        if span(src_stride)
            .and_then(|n| offset.checked_add(n))
            .is_none_or(|n| n > self.len)
            || span(dst_stride).is_none_or(|n| n > dst.len())
        {
            return false;
        }

        // A packed rectangle is one vector. Pin our writable destination pages;
        // the kernel's ordinary user copy reads the potentially truncated source.
        let (width, rows) = if src_stride == width && dst_stride == width {
            (width * rows, 1)
        } else {
            (width, rows)
        };
        let mut target = [IoVec::default(); 32];
        let mut source = target;
        let pid = std::process::id() as i32;

        for first in (0..rows).step_by(target.len()) {
            let count = target.len().min(rows - first);

            for j in 0..count {
                target[j] = IoVec {
                    ptr: dst
                        .as_mut_ptr()
                        .wrapping_add((first + j) * dst_stride)
                        .cast(),
                    len: width,
                };
                source[j] = IoVec {
                    ptr: (self.base + offset + (first + j) * src_stride) as *mut _,
                    len: width,
                };
            }

            // SAFETY: checked spans cover all iovecs. Only the kernel accesses the foreign bytes.
            // dst remains exclusively borrowed and both arrays live until the call returns.
            let copied = unsafe {
                process_vm_writev(pid, source.as_ptr(), count, target.as_ptr(), count, 0)
            };

            if copied < 0 || Some(copied as usize) != width.checked_mul(count) {
                return false;
            }
        }

        true
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: this object uniquely owns this entire mmap range.
        unsafe {
            munmap(self.base as *mut _, self.len);
        }
    }
}

/// Size-sealed output mapping. Only write operations are exposed.
pub struct OutputMemory(Mapping);
impl OutputMemory {
    pub fn new(len: usize) -> io::Result<(Self, File)> {
        Self::create(
            len,
            F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW | F_SEAL_FUTURE_WRITE,
        )
    }

    /// libwayland-server maps wl_shm pools read-write, even for XRGB backgrounds.
    pub fn wayland_pool(len: usize) -> io::Result<(Self, File)> {
        Self::create(len, F_SEAL_SEAL | F_SEAL_SHRINK | F_SEAL_GROW)
    }

    fn create(len: usize, seals: i32) -> io::Result<(Self, File)> {
        let file = anonymous_file()?;
        file.set_len(len as u64)?;
        // SAFETY: fresh memfd, positive length checked by mmap, kernel-selected address.
        let ptr = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr.addr() == MAP_FAILED {
            return Err(io::Error::last_os_error());
        }

        let mapping = Self(Mapping {
            base: ptr as usize,
            len,
        });

        // SAFETY: valid descriptor; SHRINK and GROW seal the extent before publication.
        if unsafe { fcntl(file.as_raw_fd(), F_ADD_SEALS, seals) } < 0 {
            return Err(io::Error::last_os_error());
        }

        Ok((mapping, file))
    }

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

mod opaque;
mod pixels;
pub use pixels::PixelMemory;
mod scatter;
pub use opaque::copy_opaque;

mod blend;
pub use blend::blend_argb;

mod fade;
