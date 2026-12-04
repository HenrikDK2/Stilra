use super::{IoVec, Mapping};
use std::os::fd::{AsFd, AsRawFd};

unsafe extern "C" {
    fn preadv2(fd: i32, vecs: *const IoVec, count: i32, offset: i64, flags: i32) -> isize;
    fn process_vm_readv(
        pid: i32,
        local: *const IoVec,
        n: usize,
        remote: *const IoVec,
        m: usize,
        flags: usize,
    ) -> isize;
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
        let mut targets = [IoVec::default(); 256];
        let mut sources = [IoVec::default(); 64];
        let mut padding = [0_u8; 64];
        let padding_address = padding.as_mut_ptr().cast();
        let gap = stride.checked_sub(width);
        let small_gap = gap.filter(|gap| width >= 4096 && (1..=padding.len()).contains(gap));

        loop {
            let mut n = 0;
            let mut m = 0;
            let start = offset;

            for (v, row) in sources.iter_mut().zip(rows.by_ref()) {
                if offset.checked_add(width).is_none_or(|end| end > self.len) {
                    return false;
                }

                // A client may keep its old pitch after a small window resize.
                // Consume only inter-row padding; the last row can end at EOF.
                if m != 0
                    && let Some(len) = small_gap
                {
                    targets[n] = IoVec {
                        ptr: padding_address,
                        len,
                    };
                    n += 1;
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

            if stride == width || small_gap.is_some() {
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

                let requested = total + small_gap.unwrap_or_default() * (m - 1);

                if copied == requested as isize {
                    continue;
                }

                if small_gap.is_some() {
                    // The mapping fallback reads only client pixels, skipping pitch gaps.
                    n = remove_padding(&mut targets[..n], padding_address);
                } else {
                    sources[0].len = total;
                    m = 1;
                }
            }

            // SAFETY: checked source spans stay mapped. Only the kernel reads them
            // and returns a short count or EFAULT if the pool was truncated.
            // Destinations remain live and exclusively borrowed until return.
            let copied = unsafe {
                process_vm_readv(
                    std::process::id() as i32,
                    targets.as_ptr(),
                    n,
                    sources.as_ptr(),
                    m,
                    0,
                )
            };

            if copied != total as isize {
                return false;
            }
        }
    }
}

fn remove_padding(targets: &mut [IoVec], padding: *mut std::ffi::c_void) -> usize {
    let mut count = 0;

    for index in 0..targets.len() {
        if targets[index].ptr != padding {
            targets[count] = targets[index];
            count += 1;
        }
    }

    count
}
