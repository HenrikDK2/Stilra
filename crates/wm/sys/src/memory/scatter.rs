use super::{Mapping, process_vm_writev};
use crate::syscall::IoVec;
use std::os::fd::{AsFd, AsRawFd};

unsafe extern "C" {
    fn preadv2(fd: i32, vecs: *const IoVec, count: i32, offset: i64, flags: i32) -> isize;
}

impl Mapping {
    /// Scatter packed rows into the output and the shadow, preserving clipped margins.
    pub fn scatter_rows<'a>(
        &self,
        fd: impl AsFd,
        mut offset: usize,
        stride: usize,
        width: usize,
        mut rows: impl Iterator<Item = [&'a mut [u8]; 3]>,
    ) -> bool {
        let mut targets = [IoVec::default(); 192];
        let mut sources = [IoVec::default(); 64];

        loop {
            let mut n = 0;
            let mut m = 0;
            let start = offset;

            for (v, row) in sources.iter_mut().zip(rows.by_ref()) {
                if offset.checked_add(width).is_none_or(|end| end > self.len) {
                    return false;
                }

                let mut len = 0usize;

                for slice in row.into_iter().filter(|s| !s.is_empty()) {
                    targets[n] = IoVec {
                        ptr: slice.as_mut_ptr().cast(),
                        len: slice.len(),
                    };
                    len = len.saturating_add(slice.len());
                    n += 1;
                }

                if len != width {
                    return false;
                }

                *v = IoVec {
                    ptr: (self.base + offset) as *mut _,
                    len,
                };
                offset = offset.saturating_add(stride);
                m += 1;
            }

            if m == 0 {
                return true;
            }

            let total = width * m;

            if stride == width {
                // SAFETY: the kernel writes only to the live, exclusively borrowed
                // slices. RWF_NOWAIT reads cached file data without waiting for storage.
                let copied = unsafe {
                    preadv2(
                        fd.as_fd().as_raw_fd(),
                        targets.as_ptr(),
                        n as i32,
                        start as i64,
                        8,
                    )
                };

                if copied == total as isize {
                    continue;
                }

                sources[0].len = total;
                m = 1;
            }

            // Pin compositor destinations, as in copy_rows. The kernel reads the
            // client source and reports a short copy or EFAULT on truncation.
            // SAFETY: source spans were checked, and destination slices stay
            // live and exclusively borrowed throughout this synchronous copy.
            let copied = unsafe {
                process_vm_writev(
                    std::process::id() as i32,
                    sources.as_ptr(),
                    m,
                    targets.as_ptr(),
                    n,
                    0,
                )
            };

            if copied != total as isize {
                return false;
            }
        }
    }
}
