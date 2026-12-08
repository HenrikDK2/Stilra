//! Read-only shared mappings of client files.

use super::{
    IoVec, MADV_DONTNEED, MAP_FAILED, MAP_SHARED, PROT_READ, ROWS_PER_COPY, getpagesize, madvise,
    mmap, munmap, scatter,
};

use std::{
    ffi::c_void,
    io,
    os::fd::{AsFd, AsRawFd, RawFd},
};

/// A read-only mapping. Never expose references into client-writable memory.
///
/// Another process may write or truncate the file behind the mapping, so the
/// bytes are only accessed through raw pointers or the kernel.
pub struct Mapping {
    /// Start address of the mapping.
    pub(super) base: usize,
    /// Mapped length in bytes.
    pub(super) len: usize,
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
pub(super) fn rectangle_span(rows: usize, stride: usize, width: usize) -> Option<usize> {
    (rows - 1).checked_mul(stride)?.checked_add(width)
}

/// Map `len` bytes of `fd` shared at a kernel-chosen address.
pub(super) fn map_shared(fd: RawFd, len: usize, protection: i32) -> io::Result<Mapping> {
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
