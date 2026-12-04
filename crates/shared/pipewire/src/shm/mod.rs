//! Word access to memory shared with the PipeWire daemon and peers.
//!
//! The crate never maps memory itself. Callers implement [`SharedWords`]
//! over their mapping (with real atomics for memory other processes write
//! concurrently); the plain `[u8]` implementation here serves tests and
//! single-threaded callers.

pub mod io_buffers;

use crate::{Error, Result};

/// Bounds- and alignment-checked little-endian word access to a shared
/// region.
///
/// Offsets are relative to the region start, which implementors guarantee
/// is at least 8-byte aligned. Every access checks `offset + size <=
/// byte_len()` and `offset % size == 0` and returns
/// [`Error::OutOfBounds`] or [`Error::Misaligned`] instead of panicking.
/// Read-modify-write operations are atomic in implementations over real
/// shared memory.
pub trait SharedWords {
    /// Size of the region in bytes.
    fn byte_len(&self) -> usize;

    /// Loads a `u32` at `offset`.
    fn load_u32(&self, offset: usize) -> Result<u32>;

    /// Stores a `u32` at `offset`.
    fn store_u32(&mut self, offset: usize, value: u32) -> Result<()>;

    /// Loads a `u64` at `offset`.
    fn load_u64(&self, offset: usize) -> Result<u64>;

    /// Stores a `u64` at `offset`.
    fn store_u64(&mut self, offset: usize, value: u64) -> Result<()>;

    /// Replaces the `u32` at `offset` with `new` if it equals `current`.
    /// Returns whether the exchange happened.
    fn compare_exchange_u32(&mut self, offset: usize, current: u32, new: u32) -> Result<bool>;

    /// Replaces the `u32` at `offset` with `value` and returns the old
    /// value.
    fn swap_u32(&mut self, offset: usize, value: u32) -> Result<u32>;

    /// Subtracts `value` (wrapping) from the `u32` at `offset` and returns
    /// the old value.
    fn fetch_sub_u32(&mut self, offset: usize, value: u32) -> Result<u32>;

    /// Loads an `i32` (two's complement view of the `u32`).
    fn load_i32(&self, offset: usize) -> Result<i32> {
        let word = self.load_u32(offset)?;
        Ok(i32::from_ne_bytes(word.to_ne_bytes()))
    }

    /// Stores an `i32`.
    fn store_i32(&mut self, offset: usize, value: i32) -> Result<()> {
        self.store_u32(offset, u32::from_ne_bytes(value.to_ne_bytes()))
    }

    /// Loads an `i64` (two's complement view of the `u64`).
    fn load_i64(&self, offset: usize) -> Result<i64> {
        let word = self.load_u64(offset)?;
        Ok(i64::from_ne_bytes(word.to_ne_bytes()))
    }

    /// Stores an `i64`.
    fn store_i64(&mut self, offset: usize, value: i64) -> Result<()> {
        self.store_u64(offset, u64::from_ne_bytes(value.to_ne_bytes()))
    }

    /// Loads an IEEE-754 `f32`.
    fn load_f32(&self, offset: usize) -> Result<f32> {
        Ok(f32::from_bits(self.load_u32(offset)?))
    }

    /// Stores an IEEE-754 `f32`.
    fn store_f32(&mut self, offset: usize, value: f32) -> Result<()> {
        self.store_u32(offset, value.to_bits())
    }

    /// Stores an IEEE-754 `f64`.
    fn store_f64(&mut self, offset: usize, value: f64) -> Result<()> {
        self.store_u64(offset, value.to_bits())
    }

    /// Loads an IEEE-754 `f64`.
    fn load_f64(&self, offset: usize) -> Result<f64> {
        Ok(f64::from_bits(self.load_u64(offset)?))
    }
}

/// Returns the byte range of a `size`-byte word at `offset`, or the error
/// a [`SharedWords`] access must report.
pub fn word_range(byte_len: usize, offset: usize, size: usize) -> Result<std::ops::Range<usize>> {
    let end = match offset.checked_add(size) {
        Some(end) if end <= byte_len => end,
        _ => return Err(Error::OutOfBounds { offset, size }),
    };

    if size != 0 && !offset.is_multiple_of(size) {
        return Err(Error::Misaligned { offset, size });
    }

    Ok(offset..end)
}

fn read_array<const SIZE: usize>(bytes: &[u8], offset: usize) -> Result<[u8; SIZE]> {
    let range = word_range(bytes.len(), offset, SIZE)?;
    let mut word = [0; SIZE];
    let source = bytes
        .get(range)
        .ok_or(Error::OutOfBounds { offset, size: SIZE })?;
    word.copy_from_slice(source);

    Ok(word)
}

fn write_array<const SIZE: usize>(bytes: &mut [u8], offset: usize, word: [u8; SIZE]) -> Result<()> {
    let range = word_range(bytes.len(), offset, SIZE)?;
    let target = bytes
        .get_mut(range)
        .ok_or(Error::OutOfBounds { offset, size: SIZE })?;
    target.copy_from_slice(&word);

    Ok(())
}

/// Plain little-endian access; read-modify-write ops are not atomic.
impl SharedWords for [u8] {
    fn byte_len(&self) -> usize {
        self.len()
    }

    fn load_u32(&self, offset: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(read_array(self, offset)?))
    }

    fn store_u32(&mut self, offset: usize, value: u32) -> Result<()> {
        write_array(self, offset, value.to_le_bytes())
    }

    fn load_u64(&self, offset: usize) -> Result<u64> {
        Ok(u64::from_le_bytes(read_array(self, offset)?))
    }

    fn store_u64(&mut self, offset: usize, value: u64) -> Result<()> {
        write_array(self, offset, value.to_le_bytes())
    }

    fn compare_exchange_u32(&mut self, offset: usize, current: u32, new: u32) -> Result<bool> {
        let old = self.load_u32(offset)?;

        if old != current {
            return Ok(false);
        }

        self.store_u32(offset, new)?;

        Ok(true)
    }

    fn swap_u32(&mut self, offset: usize, value: u32) -> Result<u32> {
        let old = self.load_u32(offset)?;
        self.store_u32(offset, value)?;

        Ok(old)
    }

    fn fetch_sub_u32(&mut self, offset: usize, value: u32) -> Result<u32> {
        let old = self.load_u32(offset)?;
        self.store_u32(offset, old.wrapping_sub(value))?;

        Ok(old)
    }
}
