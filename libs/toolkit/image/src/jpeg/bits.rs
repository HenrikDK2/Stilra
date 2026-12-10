//! Byte-level JPEG segment reading.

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
