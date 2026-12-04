//! Errors shared by the codec and the client-node state machine.

use std::fmt;

/// Every failure this crate reports. Decoders fail closed: any input that
/// is truncated, oversized, too deep or otherwise malformed is an error and
/// never a panic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Input ended before a declared size or field.
    Truncated,
    /// Structurally invalid input; the string names what was wrong.
    Malformed(&'static str),
    /// Nesting exceeded the decoder depth limit.
    TooDeep,
    /// A declared size exceeds the codec limits.
    TooLarge,
    /// A value had a different type than the message requires.
    UnexpectedType,
    /// Opcode not known for the addressed interface.
    UnknownOpcode { object: u32, opcode: u8 },
    /// Peer protocol or ABI version differs from the pinned set.
    VersionMismatch {
        what: &'static str,
        expected: u32,
        found: u32,
    },
    /// Message valid on the wire but not allowed in the current state.
    State(&'static str),
    /// A shared-memory access fell outside the mapped region.
    OutOfBounds { offset: usize, size: usize },
    /// A shared-memory access was not aligned to its word size.
    Misaligned { offset: usize, size: usize },
    /// The daemon reported an error for an object.
    Remote { id: u32, res: i32, message: String },
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
