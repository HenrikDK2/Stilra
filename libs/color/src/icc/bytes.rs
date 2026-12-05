//! Bounds-checked big-endian reads over profile bytes.

use std::fmt;

/// Why a profile was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IccError(pub &'static str);

impl fmt::Display for IccError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "ICC profile: {}", self.0)
    }
}

impl std::error::Error for IccError {}

const TRUNCATED: IccError = IccError("truncated data");

/// A window of profile bytes; every read checks its range.
#[derive(Clone, Copy)]
pub(super) struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    pub(super) fn new(data: &'a [u8]) -> Self {
        Self(data)
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn slice(&self, at: usize, len: usize) -> Result<&'a [u8], IccError> {
        let end = at.checked_add(len).ok_or(TRUNCATED)?;

        self.0.get(at..end).ok_or(TRUNCATED)
    }

    /// The window `[at, at + len)`.
    pub(super) fn sub(&self, at: usize, len: usize) -> Result<Self, IccError> {
        self.slice(at, len).map(Self)
    }

    pub(super) fn u8(&self, at: usize) -> Result<u8, IccError> {
        self.0.get(at).copied().ok_or(TRUNCATED)
    }

    pub(super) fn u16(&self, at: usize) -> Result<u16, IccError> {
        let bytes = self.slice(at, 2)?;

        Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    pub(super) fn u32(&self, at: usize) -> Result<u32, IccError> {
        let bytes = self.slice(at, 4)?;

        Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Signed 15.16 fixed point.
    pub(super) fn s15_16(&self, at: usize) -> Result<f32, IccError> {
        Ok(self.u32(at)? as i32 as f32 / 65536.)
    }

    /// Three s15.16 numbers.
    pub(super) fn xyz(&self, at: usize) -> Result<[f32; 3], IccError> {
        Ok([self.s15_16(at)?, self.s15_16(at + 4)?, self.s15_16(at + 8)?])
    }
}
