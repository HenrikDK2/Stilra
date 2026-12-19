use super::{Mapping, rectangle_span};
use crate::memory::{IoVec, ROWS_PER_COPY, scatter};

impl Mapping {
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

        if !self.readable() {
            return false;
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

        #[cfg(feature = "test-switches")]
        if let Some(file) = &self.portable {
            self.note_read();
            return (0..rows).all(|row| {
                let start = row * dst_stride;
                super::super::portable::read(
                    file,
                    offset + row * src_stride,
                    &mut dst[start..start + width],
                )
            }) && self.readable();
        }

        let Some(base) = self.ensure_mapped() else {
            return false;
        };

        self.note_read();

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
                    ptr: (base + offset + row * src_stride) as *mut _,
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

        self.readable()
    }
}
