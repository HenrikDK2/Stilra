//! Fixed-capacity UTF-8 stack string buffer for zero-allocation hot-path formatting.
use std::{fmt, ops::Deref};

/// Fixed-capacity UTF-8 stack buffer that truncates cleanly on char boundaries without
/// allocating on the heap.
pub struct StackBuf<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> Default for StackBuf<N> {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> StackBuf<N> {
    #[inline]
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.len = 0;
    }

    #[inline]
    pub fn as_str(&self) -> &str {
        // Invariant: only valid UTF-8 slices from `push_str` are written.
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }

    #[inline]
    pub fn push_str(&mut self, text: &str) {
        let avail = N.saturating_sub(self.len);
        let bytes = text.as_bytes();
        let copy = if bytes.len() <= avail {
            bytes.len()
        } else {
            let mut end = avail;
            while end > 0 && !text.is_char_boundary(end) {
                end -= 1;
            }
            end
        };

        self.buf[self.len..self.len + copy].copy_from_slice(&bytes[..copy]);
        self.len += copy;
    }

    #[inline]
    pub fn fmt(&mut self, args: fmt::Arguments<'_>) {
        // Truncating fixed-capacity buffer never fails.
        if fmt::Write::write_fmt(self, args).is_err() {
            debug_assert!(false, "StackBuf::write_str is infallible");
        }
    }
}

impl<const N: usize> Deref for StackBuf<N> {
    type Target = str;

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl<const N: usize> fmt::Write for StackBuf<N> {
    #[inline]
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.push_str(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::StackBuf;

    #[test]
    fn formats_and_truncates_on_utf8_boundary() {
        let mut buf = StackBuf::<16>::new();
        buf.fmt(format_args!("{} %", 100));
        assert_eq!(buf.as_str(), "100 %");

        let mut small = StackBuf::<5>::new();
        small.push_str("a€b");
        assert_eq!(small.as_str(), "a€b");

        let mut tiny = StackBuf::<3>::new();
        tiny.push_str("a€b");
        assert_eq!(tiny.as_str(), "a");
    }
}
