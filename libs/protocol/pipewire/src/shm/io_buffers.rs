//! `struct spa_io_buffers` exchange area of an output port.
//!
//! The producer publishes a buffer by writing its id, then
//! `SPA_STATUS_HAVE_DATA`; the consumer sets `SPA_STATUS_NEED_DATA` once it
//! took the buffer and may recycle it.

use super::SharedWords;
use crate::Result;
use crate::abi::{io_buffers, status};
use crate::protocol::ID_INVALID;

/// Snapshot of a port's `spa_io_buffers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoBuffersState {
    /// `SPA_STATUS_*` bits (see [`crate::abi::status`]).
    pub status: u32,
    /// Buffer id; `u32::MAX` (`SPA_ID_INVALID`) when none.
    pub buffer_id: u32,
}

impl IoBuffersState {
    /// The consumer asked for data: the previously published buffer may be
    /// reused.
    pub fn needs_data(&self) -> bool {
        self.status & status::NEED_DATA != 0
    }

    /// A published buffer is still waiting for the consumer.
    pub fn has_data(&self) -> bool {
        self.status & status::HAVE_DATA != 0
    }
}

/// Publishes `buffer_id` with `SPA_STATUS_HAVE_DATA` in the `spa_io_buffers`
/// at `offset`. The id is written before the status, as `pw_stream` does.
pub fn publish<M: SharedWords + ?Sized>(
    words: &mut M,
    offset: usize,
    buffer_id: u32,
) -> Result<()> {
    let id_offset = field(offset, io_buffers::BUFFER_ID)?;
    let status_offset = field(offset, io_buffers::STATUS)?;

    words.store_u32(id_offset, buffer_id)?;
    words.store_u32(status_offset, status::HAVE_DATA)
}

/// Clears the exchange area before a new buffer set starts using it.
pub(crate) fn reset<M: SharedWords + ?Sized>(words: &mut M, offset: usize) -> Result<()> {
    let id_offset = field(offset, io_buffers::BUFFER_ID)?;
    let status_offset = field(offset, io_buffers::STATUS)?;

    words.store_u32(id_offset, ID_INVALID)?;

    words.store_u32(status_offset, status::OK)
}

/// Reads the `spa_io_buffers` at `offset`.
pub fn read<M: SharedWords + ?Sized>(words: &M, offset: usize) -> Result<IoBuffersState> {
    let status = words.load_u32(field(offset, io_buffers::STATUS)?)?;
    let buffer_id = words.load_u32(field(offset, io_buffers::BUFFER_ID)?)?;

    Ok(IoBuffersState { status, buffer_id })
}

fn field(base: usize, offset: usize) -> Result<usize> {
    base.checked_add(offset).ok_or(crate::Error::OutOfBounds {
        offset: base,
        size: io_buffers::SIZE,
    })
}
