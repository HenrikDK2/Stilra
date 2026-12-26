//! Reading a pool in place whether or not its file is sealed.
use super::{Mapping, rectangle_span};
use crate::fault_guard::FaultGuard;

impl Mapping {
    /// A fresh view of the same pool file when this view was replaced after a
    /// fault. Keep it for one later copy attempt: existing readers must finish
    /// against the old, permanently unreadable view. A file that grows again
    /// can then supply pixels without clearing a fault seen by another reader.
    pub fn recovery_mapping(&self, file: impl std::os::fd::AsFd) -> std::io::Result<Option<Self>> {
        if self.readable() {
            Ok(None)
        } else {
            Self::new(file, self.len).map(Some)
        }
    }

    /// Lends `rows` rows of `row_bytes` at `stride` from `offset` to `visit`, like
    /// [`Mapping::image`] but for any file. An unsealed file is read under a
    /// [`FaultGuard`]: a peer that shrinks it mid-read swaps the whole mapping for
    /// zero pages instead of killing the compositor with SIGBUS. False when the
    /// rectangle does not fit, the guard is unavailable, or the file shrank during the
    /// read. A faulted mapping stays unreadable to every copy or read, including
    /// overlapping readers and retries after the file grows again.
    ///
    /// This reads the pages in this process, as [`Mapping::copy_rows`] does through
    /// the kernel, without its per-page pin and copy: one pass over the image.
    ///
    /// ```
    /// use stilra_sys_mapping::memory::{Mapping, anonymous_file};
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
        self.try_read_image(offset, stride, row_bytes, rows, visit)
            .unwrap_or(false)
    }

    /// Like [`Mapping::read_image`], but distinguishes an unavailable fault guard
    /// (`Err`) from an invalid or faulted mapping (`Ok(false)`). Only `Err` may
    /// fall back to a kernel copy; a fault must never accept the replacement pages.
    pub fn try_read_image(
        &self,
        offset: usize,
        stride: usize,
        row_bytes: usize,
        rows: usize,
        visit: impl FnOnce(&[u8]),
    ) -> std::io::Result<bool> {
        if !self.readable() {
            return Ok(false);
        }

        if let Some(bytes) = self.image(offset, stride, row_bytes, rows) {
            visit(bytes);

            return Ok(true);
        }

        if rows == 0 || row_bytes == 0 {
            return Ok(false);
        }

        let Some(span) = rectangle_span(rows, stride, row_bytes) else {
            return Ok(false);
        };

        if offset.checked_add(span).is_none_or(|end| end > self.len) {
            return Ok(false);
        }

        let Some(base) = self.ensure_mapped() else {
            return Ok(false);
        };

        let guard = FaultGuard::with_fault(base as *mut std::ffi::c_void, self.len, &self.faulted)?;

        if !self.readable() {
            return Ok(false);
        }

        self.note_read();
        // SAFETY: the range lies inside this live mapping. A truncation of the file
        // raises SIGBUS, which the guard turns into private zero pages over the same
        // range, so every read stays on mapped memory. Another process may write the
        // bytes concurrently; u8 has no invalid values and the bytes are untrusted
        // pixels, never Rust state (as in `image`).
        visit(unsafe { std::slice::from_raw_parts((base + offset) as *const u8, span) });

        Ok(guard.finish().is_ok())
    }
}

#[cfg(test)]
mod tests;
