//! Run-length packed point numbers and deltas of glyph variation data.

use crate::Read;

// Packed point numbers.
const POINT_COUNT_IS_WORD: u8 = 0x80;
const POINT_COUNT_HIGH_MASK: u8 = 0x7f;
const POINTS_ARE_WORDS: u8 = 0x80;
const POINT_RUN_COUNT_MASK: u8 = 0x7f;

// Packed deltas: the top two control bits select the delta size.
const DELTA_SIZE_SHIFT: u8 = 6;
const DELTA_RUN_COUNT_MASK: u8 = 0x3f;
const DELTAS_ARE_BYTES: u8 = 0;
const DELTAS_ARE_WORDS: u8 = 1;
const DELTAS_ARE_ZERO: u8 = 2;

/// Read one byte and advance the cursor.
fn byte(data: &mut &[u8]) -> Option<u8> {
    let (first, rest) = data.split_first()?;
    *data = rest;

    Some(*first)
}

/// Read a big-endian 16-bit word and advance the cursor.
pub(super) fn word(data: &mut &[u8]) -> Option<u16> {
    let value = data.u16(0)?;
    *data = data.get(2..)?;

    Some(value)
}

/// Read a big-endian 32-bit word and advance the cursor.
fn long(data: &mut &[u8]) -> Option<u32> {
    let value = data.u32(0)?;
    *data = data.get(4..)?;

    Some(value)
}

/// Split off the next `length` bytes and advance the cursor.
pub(super) fn take<'a>(data: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (taken, rest) = data.split_at_checked(length)?;
    *data = rest;

    Some(taken)
}

/// Decode packed point numbers. Each must be below `limit`.
pub(super) fn indices(data: &mut &[u8], limit: usize) -> Option<Vec<usize>> {
    let first = byte(data)?;

    let count = if first & POINT_COUNT_IS_WORD != 0 {
        (((first & POINT_COUNT_HIGH_MASK) as usize) << 8) | byte(data)? as usize
    } else {
        first as usize
    };

    let mut out = Vec::with_capacity(count);
    let mut point_index = 0;

    while out.len() < count {
        let control = byte(data)?;
        let run_length = (control & POINT_RUN_COUNT_MASK) as usize + 1;

        if out.len() + run_length > count {
            return None;
        }

        // Point numbers are stored as increments from the previous one.
        for _ in 0..run_length {
            point_index += if control & POINTS_ARE_WORDS != 0 {
                word(data)? as usize
            } else {
                byte(data)? as usize
            };

            if point_index >= limit {
                return None;
            }

            out.push(point_index)
        }
    }

    Some(out)
}

/// Decode `count` packed deltas.
pub(super) fn deltas(data: &mut &[u8], count: usize) -> Option<Vec<f32>> {
    let mut out = Vec::with_capacity(count);

    while out.len() < count {
        let control = byte(data)?;
        let run_length = (control & DELTA_RUN_COUNT_MASK) as usize + 1;

        if out.len() + run_length > count {
            return None;
        }

        for _ in 0..run_length {
            out.push(match control >> DELTA_SIZE_SHIFT {
                DELTAS_ARE_ZERO => 0.,
                DELTAS_ARE_WORDS => word(data)? as i16 as f32,
                DELTAS_ARE_BYTES => byte(data)? as i8 as f32,
                _ => long(data)? as i32 as f32,
            })
        }
    }

    Some(out)
}
