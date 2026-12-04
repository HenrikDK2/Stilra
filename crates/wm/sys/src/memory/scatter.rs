//! Scatter shm pool rows into several destination slices per row.

use super::{Mapping, process_vm_writev};
use crate::syscall::IoVec;

use std::os::fd::{AsFd, AsRawFd};

unsafe extern "C" {
    fn preadv2(fd: i32, vecs: *const IoVec, count: i32, offset: i64, flags: i32) -> isize;
}

/// `RWF_NOWAIT` from `<linux/fs.h>`: fail instead of waiting for uncached data.
const RWF_NOWAIT: i32 = 0x0000_0008;

/// Most source rows gathered into one kernel call.
const ROWS_PER_BATCH: usize = 64;

/// Destination slices per row, as yielded by the row iterator.
const SLICES_PER_ROW: usize = 3;

impl Mapping {
    /// Scatter packed rows into the output and the shadow, preserving clipped margins.
    ///
    /// Each row of `width` bytes starts `stride` bytes after the previous one,
    /// beginning at `offset`, and fills its non-empty destination slices in
    /// order. Returns false when a row is out of range, its slices do not sum
    /// to `width`, or the kernel copies fewer bytes.
    pub fn scatter_rows<'a>(
        &self,
        fd: impl AsFd,
        mut offset: usize,
        stride: usize,
        width: usize,
        mut rows: impl Iterator<Item = [&'a mut [u8]; SLICES_PER_ROW]>,
    ) -> bool {
        let mut targets = [IoVec::default(); ROWS_PER_BATCH * SLICES_PER_ROW];
        let mut sources = [IoVec::default(); ROWS_PER_BATCH];

        loop {
            // Gather up to one batch of rows into source and target vectors.
            let mut target_count = 0;
            let mut source_count = 0;
            let start = offset;

            for (source, row) in sources.iter_mut().zip(rows.by_ref()) {
                if offset.checked_add(width).is_none_or(|end| end > self.len) {
                    return false;
                }

                let mut len = 0usize;

                for slice in row.into_iter().filter(|s| !s.is_empty()) {
                    targets[target_count] = IoVec {
                        ptr: slice.as_mut_ptr().cast(),
                        len: slice.len(),
                    };
                    len = len.saturating_add(slice.len());
                    target_count += 1;
                }

                if len != width {
                    return false;
                }

                *source = IoVec {
                    ptr: (self.base + offset) as *mut _,
                    len,
                };
                offset = offset.saturating_add(stride);
                source_count += 1;
            }

            if source_count == 0 {
                return true;
            }

            let total = width * source_count;

            if stride == width {
                // SAFETY: the kernel writes only to the live, exclusively borrowed
                // slices. RWF_NOWAIT reads cached file data without waiting for storage.
                let copied = unsafe {
                    preadv2(
                        fd.as_fd().as_raw_fd(),
                        targets.as_ptr(),
                        target_count as i32,
                        start as i64,
                        RWF_NOWAIT,
                    )
                };

                if copied == total as isize {
                    continue;
                }

                // Packed rows are one contiguous source span.
                sources[0].len = total;
                source_count = 1;
            }

            // Pin compositor destinations, as in copy_rows. The kernel reads the
            // client source and reports a short copy or EFAULT on truncation.
            // SAFETY: source spans were checked, and destination slices stay
            // live and exclusively borrowed throughout this synchronous copy.
            let copied = unsafe {
                process_vm_writev(
                    std::process::id() as i32,
                    sources.as_ptr(),
                    source_count,
                    targets.as_ptr(),
                    target_count,
                    0,
                )
            };

            if copied != total as isize {
                return false;
            }
        }
    }
}
