//! Scatter shm pool rows into several destination slices per row.

use super::{Mapping, rectangle_span};
use crate::syscall::IoVec;

use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd};
use std::sync::atomic::Ordering::Relaxed;

unsafe extern "C" {
    fn preadv2(fd: i32, vecs: *const IoVec, count: i32, offset: i64, flags: i32) -> isize;
    fn process_vm_writev(
        pid: i32,
        local: *const IoVec,
        nlocal: usize,
        remote: *const IoVec,
        nremote: usize,
        flags: usize,
    ) -> isize;
    fn process_vm_readv(
        pid: i32,
        local: *const IoVec,
        nlocal: usize,
        remote: *const IoVec,
        nremote: usize,
        flags: usize,
    ) -> isize;
}

#[cfg(feature = "test-switches")]
pub(super) fn missing_process_vm() -> bool {
    const ENOSYS: i32 = 38;
    let pid = std::process::id() as i32;
    [process_vm_writev, process_vm_readv]
        .into_iter()
        .all(|probe| {
            // SAFETY: both vector counts are zero, so neither pointer is accessed.
            let result = unsafe { probe(pid, std::ptr::null(), 0, std::ptr::null(), 0, 0) };
            result == -1 && io::Error::last_os_error().raw_os_error() == Some(ENOSYS)
        })
}

/// Copy between this process's mappings. Both vector lists must cover
/// `total` bytes and the destinations must stay exclusively borrowed.
pub(super) unsafe fn copy_vectors(source: &[IoVec], target: &[IoVec], total: usize) -> bool {
    // getpid is a syscall on every call; nothing here forks without exec, so the id
    // read once stays this process's.
    static PID: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    let pid = *PID.get_or_init(|| std::process::id() as i32);
    // SAFETY: the caller checked both lists and keeps their mappings alive.
    let written = unsafe {
        process_vm_writev(
            pid,
            source.as_ptr(),
            source.len(),
            target.as_ptr(),
            target.len(),
            0,
        )
    };

    if written == total as isize {
        return true;
    }

    let write_error = (written < 0).then(std::io::Error::last_os_error);
    // Device-backed scanout pages can be writable but impossible to pin.
    // Pin the SHM source instead and let the kernel write the local target.
    // SAFETY: the same spans remain valid. The kernel handles source faults.
    let read = unsafe {
        process_vm_readv(
            pid,
            target.as_ptr(),
            target.len(),
            source.as_ptr(),
            source.len(),
            0,
        )
    };

    if read == total as isize {
        return true;
    }

    let read_error = (read < 0).then(std::io::Error::last_os_error);
    eprintln!(
        "SHM copy failed: expected {total} bytes, process_vm_writev={written} {write_error:?}, \
         process_vm_readv={read} {read_error:?}"
    );

    false
}

/// `RWF_NOWAIT` from `<linux/fs.h>`: fail instead of waiting for uncached data.
const RWF_NOWAIT: i32 = 0x0000_0008;

/// Whether this kernel refuses `RWF_NOWAIT` reads of `file`.
#[cfg(test)]
pub(super) fn refuses_nowait(file: &std::fs::File) -> bool {
    let mut byte = [0u8; 1];
    let vec = IoVec {
        ptr: byte.as_mut_ptr().cast(),
        len: 1,
    };

    // SAFETY: one live vector of one writable byte.
    let read = unsafe { preadv2(file.as_raw_fd(), &vec, 1, 0, RWF_NOWAIT) };

    read < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Unsupported
}

/// Keep all three destination slices per row below Linux's 1024-vector limit.
const ROWS_PER_BATCH: usize = 256;

/// Most pitched source rows gathered into one packed-destination copy.
const PACKED_ROWS_PER_BATCH: usize = 128;

/// Destination slices per row, as yielded by the row iterator.
const SLICES_PER_ROW: usize = 3;

impl Mapping {
    /// Copy pitched rows into one packed image. Returns false if the pitches
    /// or backing storage cannot supply the entire destination.
    pub fn copy_packed_rows(
        &self,
        offset: usize,
        stride: usize,
        width: usize,
        dst: &mut [u8],
    ) -> bool {
        if dst.is_empty() {
            return true;
        }

        if !self.readable() || width == 0 || !dst.len().is_multiple_of(width) {
            return false;
        }

        let rows = dst.len() / width;
        #[cfg(feature = "test-switches")]
        if self.portable.is_some() {
            return self.copy_rows(offset, stride, dst, width, width, rows);
        }

        let end = rectangle_span(rows, stride, width).and_then(|span| offset.checked_add(span));

        if end.is_none_or(|end| end > self.len) {
            eprintln!(
                "SHM source out of range: pool={} offset={offset} \
                 stride={stride} width={width} rows={rows}",
                self.len
            );
            return false;
        }

        let Some(base) = self.ensure_mapped() else {
            return false;
        };

        self.note_read();
        let mut source = [MaybeUninit::<IoVec>::uninit(); PACKED_ROWS_PER_BATCH];
        let batch_rows = rows.min(PACKED_ROWS_PER_BATCH);

        for (batch, bytes) in dst.chunks_mut(batch_rows * width).enumerate() {
            let count = bytes.len() / width;
            let start = offset + batch * batch_rows * stride;

            for (row, slot) in source[..count].iter_mut().enumerate() {
                slot.write(IoVec {
                    ptr: (base + start + row * stride) as *mut _,
                    len: width,
                });
            }

            let target = IoVec {
                ptr: bytes.as_mut_ptr().cast(),
                len: bytes.len(),
            };

            // SAFETY: exactly `count` entries are initialized above. The
            // checked span covers their source rows, and `bytes` is exclusively
            // borrowed until the synchronous kernel copy returns.
            if !unsafe {
                let source = std::slice::from_raw_parts(source.as_ptr().cast::<IoVec>(), count);
                copy_vectors(source, &[target], bytes.len())
            } {
                return false;
            }
        }

        self.readable()
    }

    /// Read cached file data into `targets` without waiting for storage. False when the
    /// read is short or fails; a file that does not support `RWF_NOWAIT` (memfd and
    /// tmpfs on current kernels) is asked once and never again.
    ///
    /// # Safety
    /// `targets` must be live, disjoint, exclusively borrowed and hold `total` bytes.
    unsafe fn read_cached(&self, fd: i32, targets: &[IoVec], offset: usize, total: usize) -> bool {
        if self.uncached.load(Relaxed) {
            return false;
        }

        // SAFETY: the caller's contract covers every vector the kernel writes.
        let copied = unsafe {
            preadv2(
                fd,
                targets.as_ptr(),
                targets.len() as i32,
                offset as i64,
                RWF_NOWAIT,
            )
        };

        if copied < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Unsupported {
            self.uncached.store(true, Relaxed);
        }

        copied == total as isize
    }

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
        if !self.readable() {
            return false;
        }

        #[cfg(feature = "test-switches")]
        if let Some(file) = &self.portable {
            self.note_read();
            return rows.all(|mut row| {
                if offset.checked_add(width).is_none_or(|end| end > self.len)
                    || row
                        .iter()
                        .map(|s| s.len())
                        .try_fold(0usize, usize::checked_add)
                        != Some(width)
                {
                    return false;
                }

                let mut pos = offset;
                offset = offset.saturating_add(stride);
                if stride == width && !self.cached_reads_refused() {
                    let targets = row.each_mut().map(|slice| IoVec {
                        ptr: slice.as_mut_ptr().cast(),
                        len: slice.len(),
                    });
                    // SAFETY: all three slices are exclusively borrowed, with a checked
                    // total width. Use the retained file even for cached reads.
                    if unsafe { self.read_cached(file.as_raw_fd(), &targets, pos, width) } {
                        return true;
                    }
                }
                for slice in row.into_iter().filter(|s| !s.is_empty()) {
                    if !super::portable::read(file, pos, slice) {
                        return false;
                    }
                    pos += slice.len();
                }

                true
            }) && self.readable();
        }

        let mut targets = [IoVec::default(); ROWS_PER_BATCH * SLICES_PER_ROW];
        let mut sources = [IoVec::default(); ROWS_PER_BATCH];
        let packed = stride == width;
        self.note_read();

        loop {
            // Gather up to one batch of rows into source and target vectors.
            let mut target_count = 0;
            let mut source_count = 0;
            let start = offset;

            for (source, row) in sources.iter_mut().zip(rows.by_ref()) {
                if offset.checked_add(width).is_none_or(|end| end > self.len) {
                    eprintln!(
                        "SHM source out of range: pool={} offset={offset} width={width}",
                        self.len
                    );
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
                    eprintln!("SHM destination row has {len} bytes, expected {width}");
                    return false;
                }

                if !packed {
                    let Some(base) = self.ensure_mapped() else {
                        return false;
                    };
                    *source = IoVec {
                        ptr: (base + offset) as *mut _,
                        len,
                    };
                }

                offset = offset.saturating_add(stride);
                source_count += 1;
            }

            if source_count == 0 {
                return self.readable();
            }

            let total = width * source_count;

            let cached = &targets[..target_count];
            let fd = fd.as_fd().as_raw_fd();

            // SAFETY: the kernel writes only to the live, exclusively borrowed slices.
            if packed && unsafe { self.read_cached(fd, cached, start, total) } {
                continue;
            }

            if packed {
                let Some(base) = self.ensure_mapped() else {
                    return false;
                };
                sources[0] = IoVec {
                    ptr: (base + start) as *mut _,
                    len: total,
                };
                source_count = 1;
            }

            // Pin compositor destinations, as in copy_rows. The kernel reads the
            // client source and reports a short copy or EFAULT on truncation.
            // SAFETY: source spans were checked, and destination slices stay
            // live and exclusively borrowed throughout this synchronous copy.
            if !unsafe { copy_vectors(&sources[..source_count], &targets[..target_count], total) } {
                return false;
            }
        }
    }
}
