//! Reading a pool in place whether or not its file is sealed.
use super::{Mapping, rectangle_span};
use crate::fault_guard::FaultGuard;

impl Mapping {
    /// Lends `rows` rows of `row_bytes` at `stride` from `offset` to `visit`, like
    /// [`Mapping::image`] but for any file. An unsealed file is read under a
    /// [`FaultGuard`]: a peer that shrinks it mid-read swaps the whole mapping for
    /// zero pages instead of killing the compositor with SIGBUS. False when the
    /// rectangle does not fit, the guard is unavailable, or the file shrank during the
    /// read; the mapping then reads zeros for good and its pool is unreadable.
    ///
    /// This reads the pages in this process, as [`Mapping::copy_rows`] does through
    /// the kernel, without its per-page pin and copy: one pass over the image.
    ///
    /// ```
    /// use stilra_sys::memory::{Mapping, anonymous_file};
    /// use std::os::unix::fs::FileExt;
    /// let file = anonymous_file().unwrap();
    /// file.set_len(64).unwrap();
    /// file.write_all_at(&[7; 64], 0).unwrap();
    /// let map = Mapping::new(&file, 64).unwrap();
    /// let mut seen = 0;
    /// assert!(map.read_image(8, 16, 8, 3, |bytes| seen = bytes.len()));
    /// assert_eq!(seen, 40);
    /// assert!(!map.read_image(16, 16, 8, 4, |_| {}));
    /// ```
    pub fn read_image(
        &self,
        offset: usize,
        stride: usize,
        row_bytes: usize,
        rows: usize,
        visit: impl FnOnce(&[u8]),
    ) -> bool {
        if let Some(bytes) = self.image(offset, stride, row_bytes, rows) {
            visit(bytes);

            return true;
        }

        if rows == 0 || row_bytes == 0 {
            return false;
        }

        let Some(span) = rectangle_span(rows, stride, row_bytes) else {
            return false;
        };

        if offset.checked_add(span).is_none_or(|end| end > self.len) {
            return false;
        }

        let Ok(guard) = FaultGuard::new(self.base as *mut std::ffi::c_void, self.len) else {
            return false;
        };

        self.note_read();
        // SAFETY: the range lies inside this live mapping. A truncation of the file
        // raises SIGBUS, which the guard turns into private zero pages over the same
        // range, so every read stays on mapped memory. Another process may write the
        // bytes concurrently; u8 has no invalid values and the bytes are untrusted
        // pixels, never Rust state (as in `image`).
        visit(unsafe { std::slice::from_raw_parts((self.base + offset) as *const u8, span) });

        guard.finish().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Mapping, anonymous_file};

    #[test]
    fn a_pool_truncated_under_the_reader_reads_as_unreadable() {
        let file = anonymous_file().unwrap();
        file.set_len(4 * 4096).unwrap();
        let map = Mapping::new(&file, 4 * 4096).unwrap();
        assert!(map.read_image(0, 4096, 4096, 4, |_| {}));

        // The peer shrinks its pool: reading past the end would raise SIGBUS.
        file.set_len(0).unwrap();
        let mut sum = 0u64;
        let read = map.read_image(0, 4096, 4096, 4, |bytes| {
            sum = bytes.iter().map(|byte| u64::from(*byte)).sum();
        });

        assert!(!read);
        assert_eq!(sum, 0, "the guard swapped in zero pages");
    }
}
