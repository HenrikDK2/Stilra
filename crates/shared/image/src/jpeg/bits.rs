//! Byte-level segment reading and the entropy-coded bit reader.

use super::HuffmanTable;
use crate::Error;

/// Marker bytes start with 0xff; inside entropy-coded data 0xff is followed by a stuffed 0.
const MARKER_PREFIX: u8 = 0xff;

/// Splits `len` bytes off the front of `input`.
pub(super) fn take<'a>(input: &mut &'a [u8], len: usize) -> Result<&'a [u8], Error> {
    let (head, rest) = input.split_at_checked(len).ok_or("truncated JPEG")?;
    *input = rest;

    Ok(head)
}

pub(super) fn byte(input: &mut &[u8]) -> Result<u8, Error> {
    Ok(take(input, 1)?[0])
}

/// Reads a big-endian 16-bit value.
pub(super) fn word(input: &mut &[u8]) -> Result<usize, Error> {
    let bytes = take(input, 2)?;
    Ok(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
}

/// Reads a marker code, skipping any fill bytes after the prefix.
pub(super) fn marker(input: &mut &[u8]) -> Result<u8, Error> {
    if byte(input)? != MARKER_PREFIX {
        return Err("missing JPEG marker");
    }

    loop {
        let code = byte(input)?;

        if code != MARKER_PREFIX {
            return Ok(code);
        }
    }
}

/// MSB-first bit reader over entropy-coded scan data.
pub(super) struct Bits<'a> {
    input: &'a [u8],
    /// Byte currently being consumed.
    current: u8,
    /// Bits of `current` not yet consumed.
    remaining: u8,
}

impl<'a> Bits<'a> {
    pub(super) fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            current: 0,
            remaining: 0,
        }
    }

    /// Input after the last byte the reader has started consuming.
    pub(super) fn rest(&self) -> &'a [u8] {
        self.input
    }

    /// Drops buffered bits and reads the restart marker expected next.
    pub(super) fn restart_marker(&mut self) -> Result<u8, Error> {
        self.remaining = 0;
        marker(&mut self.input)
    }

    /// Reads `n` bits as an unsigned value.
    pub(super) fn bits(&mut self, n: u8) -> Result<i32, Error> {
        let mut value = 0;

        for _ in 0..n {
            if self.remaining == 0 {
                self.current = byte(&mut self.input)?;

                if self.current == MARKER_PREFIX && byte(&mut self.input)? != 0 {
                    return Err("unexpected entropy marker");
                }

                self.remaining = 8;
            }

            self.remaining -= 1;
            value = value * 2 + i32::from((self.current >> self.remaining) & 1);
        }

        Ok(value)
    }

    /// Reads an `n`-bit magnitude category value and extends it to its signed value.
    pub(super) fn signed(&mut self, n: u8) -> Result<i32, Error> {
        if n > 15 {
            return Err("excess JPEG magnitude");
        }

        let value = self.bits(n)?;

        Ok(if n != 0 && value < 1 << (n - 1) {
            value + 1 - (1 << n)
        } else {
            value
        })
    }

    /// Decodes one Huffman symbol from `table`.
    pub(super) fn symbol(&mut self, table: &HuffmanTable) -> Result<u8, Error> {
        let mut code = 0;
        let mut first_index = 0usize;

        for &count in &table.counts {
            code = code * 2 + self.bits(1)?;

            if code < i32::from(count) {
                return table
                    .values
                    .get(first_index + code as usize)
                    .copied()
                    .ok_or("missing Huffman code");
            }

            code -= i32::from(count);
            first_index += usize::from(count);
        }

        Err("invalid JPEG Huffman code")
    }
}
