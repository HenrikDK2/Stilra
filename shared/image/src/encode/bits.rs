//! Least-significant-bit-first writer for deflate streams.

#[derive(Default)]
pub(super) struct BitWriter {
    pub(super) bytes: Vec<u8>,
    accumulator: u64,
    count: u32,
}

impl BitWriter {
    /// Appends the low `count` bits of `value`; `count` is at most 32.
    pub(super) fn put(&mut self, value: u32, count: u32) {
        self.accumulator |= u64::from(value) << self.count;
        self.count += count;

        while self.count >= 8 {
            self.bytes.push(self.accumulator as u8);
            self.accumulator >>= 8;
            self.count -= 8;
        }
    }

    /// Pads with zero bits to the next byte boundary.
    pub(super) fn align(&mut self) {
        if self.count > 0 {
            self.bytes.push(self.accumulator as u8);
            self.accumulator = 0;
            self.count = 0;
        }
    }

    /// Ends the stream on a byte boundary with an empty stored block, so
    /// another stream can be appended.
    pub(super) fn sync(&mut self) {
        // Non-final stored block header.
        self.put(0, 3);
        self.align();
        self.bytes.extend_from_slice(&[0x00, 0x00, 0xff, 0xff]);
    }
}
