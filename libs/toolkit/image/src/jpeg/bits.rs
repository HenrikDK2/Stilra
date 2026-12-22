//! Byte-level JPEG segment reading.

use super::{EOI, SOS};
use crate::Error;
use std::borrow::Cow;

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

/// Reads the next marker code, skipping stray bytes before it and fill bytes after its prefix.
pub(super) fn marker(input: &mut &[u8]) -> Result<u8, Error> {
    loop {
        while byte(input)? != MARKER_PREFIX {}

        let code = loop {
            let code = byte(input)?;

            if code != MARKER_PREFIX {
                break code;
            }
        };

        // A stuffed zero makes the prefix data.
        if code != 0 {
            return Ok(code);
        }
    }
}

/// The file without the stray bytes before its header markers, which the full decoder refuses.
pub(super) fn without_stray_bytes(source: &[u8]) -> Cow<'_, [u8]> {
    let mut tidy = Vec::new();
    let mut copied = 0;
    let mut input = source.strip_prefix(crate::JPEG_SOI).unwrap_or_default();

    loop {
        let start = source.len() - input.len();
        let Ok(code) = marker(&mut input) else {
            break;
        };
        let prefix = source.len() - input.len() - 2;

        if source[start..prefix]
            .iter()
            .any(|&byte| byte != MARKER_PREFIX)
        {
            tidy.extend_from_slice(&source[copied..start]);
            copied = prefix;
        }

        if matches!(code, SOS | EOI) {
            break;
        }

        let segment = word(&mut input).map(|length| length.saturating_sub(2));

        if segment.and_then(|length| take(&mut input, length)).is_err() {
            break;
        }
    }

    if copied == 0 {
        return Cow::Borrowed(source);
    }

    tidy.extend_from_slice(&source[copied..]);
    Cow::Owned(tidy)
}
