//! Per-unit decompression and the horizontal predictor.

use super::{ifd::Compression, lzw};
use crate::{Error, inflate};

/// Returns exactly `expected` bytes of raw samples from one strip or tile.
pub fn unit(data: &[u8], compression: Compression, expected: usize) -> Result<Vec<u8>, Error> {
    let raw = match compression {
        Compression::None => data.get(..expected).map(<[u8]>::to_vec),
        Compression::PackBits => Some(packbits(data, expected)),
        Compression::Lzw => Some(lzw::decode(data, expected)?),
        Compression::Deflate => {
            let mut raw = Vec::with_capacity(capacity(data, expected));
            inflate::decode(data, expected, |piece| {
                raw.extend_from_slice(piece);
                Ok(())
            })?;
            Some(raw)
        }
    };

    raw.filter(|raw| raw.len() == expected)
        .ok_or("short tiff data")
}

/// Initial allocation: a header cannot claim more output than the data can expand to.
pub fn capacity(data: &[u8], expected: usize) -> usize {
    expected.min(data.len().saturating_mul(4096))
}

/// Run-length decoding; a damaged run ends the unit early.
fn packbits(data: &[u8], expected: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(capacity(data, expected));
    let mut input = data.iter();

    while output.len() < expected {
        let Some(&header) = input.next() else {
            break;
        };

        let header = header as i8;

        if header >= 0 {
            let literal = input.as_slice().get(..usize::from(header as u8) + 1);

            let Some(literal) = literal else {
                break;
            };

            output.extend_from_slice(literal);
            input.nth(literal.len() - 1);
        } else if header != -128 {
            let Some(&value) = input.next() else {
                break;
            };

            output.resize(output.len() + 1 + usize::from(header.unsigned_abs()), value);
        }
    }

    output.truncate(expected);

    output
}

/// Undoes horizontal differencing in place, one row of `row_bytes` at a time.
pub fn undo_predictor(raw: &mut [u8], row_bytes: usize, samples: usize) {
    for row in raw.chunks_exact_mut(row_bytes) {
        for index in samples..row.len() {
            row[index] = row[index].wrapping_add(row[index - samples]);
        }
    }
}
