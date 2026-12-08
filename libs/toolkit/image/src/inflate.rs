//! Streaming zlib decoder (RFC 1950 framing around RFC 1951 deflate).

mod huffman;
#[cfg(test)]
mod tests;

use crate::Error;
use huffman::{Bits, END_OF_BLOCK, Trees};

/// Two header bytes, at least one block-header byte, and the Adler-32 trailer.
const MIN_ZLIB_LEN: usize = 6;
const ZLIB_HEADER_LEN: usize = 2;
const ADLER_LEN: usize = 4;

/// Compression method value for deflate in the low nibble of the first header byte.
const DEFLATE_METHOD: u8 = 8;
/// Largest window size field: 2^(7 + 8) = 32 KiB.
const MAX_WINDOW_FIELD: u8 = 7;
/// Header flag for a preset dictionary, which PNG forbids.
const PRESET_DICTIONARY: u8 = 0x20;

/// Deflate block types.
const STORED_BLOCK: u32 = 0;
const FIXED_BLOCK: u32 = 1;
const DYNAMIC_BLOCK: u32 = 2;

/// Output kept beyond the history window before it is handed to the sink.
/// Covers one maximal stored block.
const FLUSH_SLACK: usize = 65536;
const MAX_MATCH_LEN: usize = 258;

/// First literal/length symbol that encodes a match length.
const FIRST_LENGTH_SYMBOL: u16 = 257;
const LAST_LENGTH_SYMBOL: u16 = 285;
/// Length code without extra bits that encodes the maximum match length.
const MAX_LENGTH_CODE: u32 = 28;
/// Distance codes 30 and 31 are reserved.
const DISTANCE_CODES: u32 = 30;

const ADLER_MODULUS: u32 = 65521;
/// Most bytes summed before the Adler-32 sums can overflow `u32`.
const ADLER_CHUNK: usize = 5552;

/// Running Adler-32 checksum.
struct Adler32 {
    sum: u32,
    sum_of_sums: u32,
}

impl Adler32 {
    fn new() -> Self {
        Self {
            sum: 1,
            sum_of_sums: 0,
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(ADLER_CHUNK) {
            let (blocks, tail) = chunk.as_chunks::<16>();

            // Per block: each byte adds to `sum` once and to `sum_of_sums`
            // once for itself and every later byte, so weights run 16..=1.
            // Same totals as the byte loop below, in a vectorizable form.
            for block in blocks {
                let mut plain = 0;
                let mut weighted = 0;

                for (index, &byte) in block.iter().enumerate() {
                    plain += u32::from(byte);
                    weighted += (16 - index as u32) * u32::from(byte);
                }

                self.sum_of_sums += self.sum * 16 + weighted;
                self.sum += plain;
            }

            for &byte in tail {
                self.sum += u32::from(byte);
                self.sum_of_sums += self.sum;
            }

            self.sum %= ADLER_MODULUS;
            self.sum_of_sums %= ADLER_MODULUS;
        }
    }

    fn value(&self) -> u32 {
        (self.sum_of_sums << 16) | self.sum
    }
}

/// Decoded bytes not yet discarded, plus the sink that receives them.
///
/// `buffer[..sent]` was already passed to `send`; after a flush `buffer`
/// keeps only the last `window` bytes as match history.
struct Output<F> {
    buffer: Vec<u8>,
    /// Bytes dropped from the front of `buffer` so far.
    consumed: usize,
    sent: usize,
    /// History size from the zlib header.
    window: usize,
    /// Exact number of bytes the stream must produce.
    size: usize,
    checksum: Adler32,
    send: F,
}

impl<F: FnMut(&[u8]) -> Result<(), Error>> Output<F> {
    fn new(size: usize, window: usize, send: F) -> Self {
        Self {
            buffer: Vec::with_capacity(size.min(window + FLUSH_SLACK + MAX_MATCH_LEN)),
            consumed: 0,
            sent: 0,
            window,
            size,
            checksum: Adler32::new(),
            send,
        }
    }

    /// Total bytes decoded so far.
    #[inline]
    fn produced(&self) -> usize {
        self.consumed + self.buffer.len()
    }

    /// Bytes the stream may still produce.
    #[inline]
    fn remaining(&self) -> usize {
        self.size - self.produced()
    }

    /// Sends new bytes, then drops all but the history window.
    fn flush(&mut self) -> Result<(), Error> {
        let fresh = &self.buffer[self.sent..];
        (self.send)(fresh)?;
        self.checksum.update(fresh);

        let discard = self.buffer.len().saturating_sub(self.window);
        self.buffer.copy_within(discard.., 0);
        self.buffer.truncate(self.buffer.len() - discard);
        self.sent = self.buffer.len();
        self.consumed += discard;

        Ok(())
    }

    #[inline]
    fn flush_if_full(&mut self) -> Result<(), Error> {
        if self.buffer.len() >= self.window + FLUSH_SLACK {
            self.flush()?;
        }

        Ok(())
    }

    /// Appends `length` bytes copied from `distance` bytes back.
    #[inline]
    fn copy_match(&mut self, length: usize, distance: usize) -> Result<(), Error> {
        if distance > self.window || distance > self.buffer.len() || length > self.remaining() {
            return Err("invalid backreference");
        }

        let start = self.buffer.len() - distance;

        if distance == 1 {
            self.buffer
                .resize(self.buffer.len() + length, self.buffer[start]);
            return Ok(());
        }

        // Copy in pieces so overlapping matches repeat the bytes just written.
        let mut remaining = length;

        while remaining > 0 {
            let count = remaining.min(self.buffer.len() - start);
            self.buffer.extend_from_within(start..start + count);
            remaining -= count;
        }

        Ok(())
    }
}

/// Validates the zlib header and returns the history window size.
fn window_size(bytes: &[u8]) -> Result<usize, Error> {
    if bytes.len() < MIN_ZLIB_LEN {
        return Err("short zlib stream");
    }

    let method_and_window = bytes[0];
    let flags = bytes[1];
    let window_field = method_and_window >> 4;
    let header = u16::from_be_bytes([method_and_window, flags]);

    if method_and_window & 15 != DEFLATE_METHOD
        || window_field > MAX_WINDOW_FIELD
        || flags & PRESET_DICTIONARY != 0
        || !header.is_multiple_of(31)
    {
        return Err("invalid zlib header");
    }

    // The window is 2^(8 + field) bytes.
    Ok(256usize << window_field)
}

/// Decodes a stored block: byte-aligned length, its complement, raw bytes.
fn stored_block<F>(bits: &mut Bits<'_>, output: &mut Output<F>) -> Result<(), Error>
where
    F: FnMut(&[u8]) -> Result<(), Error>,
{
    bits.align_to_byte();
    let length = bits.read(16)?;
    let complement = bits.read(16)?;

    if complement != length ^ 0xffff || length as usize > output.remaining() {
        return Err("bad stored block");
    }

    let length = length as usize;
    let block = bits.bytes.get(..length).ok_or("short stored block")?;
    output.buffer.extend_from_slice(block);
    bits.bytes = &bits.bytes[length..];
    output.flush_if_full()
}

/// Reads the match length for a length symbol, including its extra bits.
#[inline]
fn match_length(bits: &mut Bits<'_>, symbol: u16) -> Result<usize, Error> {
    let code = u32::from(symbol - FIRST_LENGTH_SYMBOL);

    let length = match code {
        0..=7 => code + 3,
        MAX_LENGTH_CODE => MAX_MATCH_LEN as u32,
        _ => {
            let extra_bits = (code / 4 - 1) as u8;
            3 + ((4 + code % 4) << extra_bits) + bits.read(extra_bits)?
        }
    };

    Ok(length as usize)
}

/// Reads a distance symbol and its extra bits.
#[inline]
fn match_distance(bits: &mut Bits<'_>, trees: &Trees) -> Result<usize, Error> {
    let code = u32::from(trees.distances.symbol(bits)?);

    if code >= DISTANCE_CODES {
        return Err("reserved distance");
    }

    let distance = if code < 4 {
        code + 1
    } else {
        let extra_bits = (code / 2 - 1) as u8;
        1 + ((2 + code % 2) << extra_bits) + bits.read(extra_bits)?
    };

    Ok(distance as usize)
}

/// Decodes symbols of a fixed or dynamic block up to its end code.
///
/// Keep a single call site: inlined into `decode`, the bit reader state
/// stays in registers instead of being stored after every bit.
#[inline]
fn compressed_block<F>(
    bits: &mut Bits<'_>,
    trees: &Trees,
    output: &mut Output<F>,
) -> Result<(), Error>
where
    F: FnMut(&[u8]) -> Result<(), Error>,
{
    loop {
        output.flush_if_full()?;

        match trees.literals.symbol(bits)? {
            literal @ 0..=255 if output.produced() < output.size => {
                output.buffer.push(literal as u8)
            }
            END_OF_BLOCK => return Ok(()),
            symbol @ FIRST_LENGTH_SYMBOL..=LAST_LENGTH_SYMBOL => {
                let length = match_length(bits, symbol)?;
                let distance = match_distance(bits, trees)?;
                output.copy_match(length, distance)?;
            }
            _ => return Err("invalid literal or excess output"),
        }
    }
}

/// Decodes exactly `size` bytes (the PNG filtered scanlines) and passes them
/// to `send` in order, in pieces of any length.
pub fn decode(
    bytes: &[u8],
    size: usize,
    send: impl FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    let window = window_size(bytes)?;
    let (body, checksum) = bytes.split_at(bytes.len() - ADLER_LEN);
    let mut bits = Bits::new(&body[ZLIB_HEADER_LEN..]);
    let mut output = Output::new(size, window, send);

    loop {
        let is_final = bits.read(1)? != 0;
        let block_type = bits.read(2)?;

        match block_type {
            STORED_BLOCK => stored_block(&mut bits, &mut output)?,
            FIXED_BLOCK | DYNAMIC_BLOCK => {
                let trees = if block_type == FIXED_BLOCK {
                    Trees::fixed()?
                } else {
                    Trees::dynamic(&mut bits)?
                };
                compressed_block(&mut bits, &trees, &mut output)?;
            }
            _ => return Err("reserved deflate block"),
        }

        if is_final {
            break;
        }
    }

    if !bits.bytes.is_empty() || output.produced() != size {
        return Err("unexpected zlib length");
    }

    output.flush()?;

    if output.checksum.value().to_be_bytes() != checksum {
        return Err("bad Adler-32");
    }

    Ok(())
}
