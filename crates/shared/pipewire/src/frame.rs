//! Native protocol message framing, protocol version 3
//! (`src/modules/module-protocol-native/connection.c`).
//!
//! Each message is a 16-byte header followed by `size` payload bytes (a
//! POD struct, optionally followed by a footer POD; opaque here):
//!
//! | word | content                               |
//! |------|---------------------------------------|
//! | 0    | object id                             |
//! | 1    | `opcode << 24 \| (size & 0xffffff)`   |
//! | 2    | sequence number                       |
//! | 3    | number of fds sent with this message  |
//!
//! Fds travel as `SCM_RIGHTS` alongside the stream and are consumed in
//! message order; [`FdCursor`] tracks that order by index only. Version 0
//! (8-byte header) is not supported.

use std::ops::Range;

use crate::{Error, Result};

/// `HDR_SIZE`: header bytes per message.
pub const HEADER_SIZE: usize = 16;

/// Largest payload the 24-bit size field can carry.
pub const MAX_PAYLOAD_SIZE: usize = 0x00ff_ffff;

/// `MAX_FDS`: fds one connection buffers at most.
pub const MAX_FDS: usize = 1024;

/// `MAX_FDS_MSG`: fds per `sendmsg` call.
pub const MAX_FDS_PER_SEND: usize = 28;

/// `SPA_ASYNC_SEQ_MASK` (`spa/include/spa/utils/result.h`): the sender
/// numbers messages `seq = (seq + 1) & SEQ_MASK`.
pub const SEQ_MASK: u32 = (1 << 30) - 1;

const SIZE_MASK: u32 = 0x00ff_ffff;

const OPCODE_SHIFT: u32 = 24;

/// Decoded message header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageHeader {
    /// Addressed proxy or resource id.
    pub object_id: u32,
    /// Method or event index of the object's interface.
    pub opcode: u8,
    /// Payload bytes after the header.
    pub size: u32,
    pub seq: u32,
    /// Fds that belong to this message.
    pub n_fds: u32,
}

/// A complete message found by [`decode`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub header: MessageHeader,
    pub payload: &'a [u8],
    /// Bytes of input this message occupies (header plus payload).
    pub consumed: usize,
}

/// Position of a message being written by [`begin_message`].
#[derive(Debug, PartialEq, Eq)]
#[must_use = "finish the message with end_message"]
pub struct MessageStart {
    offset: usize,
}

/// Decodes the message at the start of `input`.
///
/// Returns `Ok(None)` when `input` holds only part of a message; read more
/// and call again with the same start. Fails with [`Error::TooLarge`] when
/// the payload exceeds `max_payload` or a message claims more than
/// [`MAX_FDS`] fds.
pub fn decode(input: &[u8], max_payload: usize) -> Result<Option<Frame<'_>>> {
    let Some(header_bytes) = input.first_chunk::<HEADER_SIZE>() else {
        return Ok(None);
    };

    let header = parse_header(header_bytes);
    let size = header.size as usize;

    if size > max_payload || header.n_fds as usize > MAX_FDS {
        return Err(Error::TooLarge);
    }

    let consumed = HEADER_SIZE + size;

    let Some(payload) = input.get(HEADER_SIZE..consumed) else {
        return Ok(None);
    };

    Ok(Some(Frame {
        header,
        payload,
        consumed,
    }))
}

/// Appends a header with a zero size to `out`; write the payload after it,
/// then call [`end_message`].
pub fn begin_message(out: &mut Vec<u8>, object_id: u32, opcode: u8, seq: u32) -> MessageStart {
    let offset = out.len();
    let opcode_word = u32::from(opcode) << OPCODE_SHIFT;

    for word in [object_id, opcode_word, seq, 0] {
        out.extend_from_slice(&word.to_le_bytes());
    }

    MessageStart { offset }
}

/// Patches payload size and `n_fds` into the header written by
/// [`begin_message`]. A payload over [`MAX_PAYLOAD_SIZE`] is removed again
/// and reported as [`Error::TooLarge`].
pub fn end_message(out: &mut Vec<u8>, start: MessageStart, n_fds: u32) -> Result<()> {
    let payload_start = start
        .offset
        .checked_add(HEADER_SIZE)
        .filter(|&end| end <= out.len())
        .ok_or(Error::State("message start not in buffer"))?;
    let size = out.len() - payload_start;

    if size > MAX_PAYLOAD_SIZE {
        out.truncate(start.offset);
        return Err(Error::TooLarge);
    }

    let header = out
        .get_mut(start.offset..payload_start)
        .and_then(|bytes| <&mut [u8; HEADER_SIZE]>::try_from(bytes).ok())
        .ok_or(Error::State("message start not in buffer"))?;
    let opcode_word = parse_header(header).opcode_word();
    let size_word = (opcode_word & !SIZE_MASK) | size as u32;

    header[4..8].copy_from_slice(&size_word.to_le_bytes());
    header[12..16].copy_from_slice(&n_fds.to_le_bytes());

    Ok(())
}

impl MessageHeader {
    fn opcode_word(&self) -> u32 {
        (u32::from(self.opcode) << OPCODE_SHIFT) | self.size
    }
}

fn parse_header(bytes: &[u8; HEADER_SIZE]) -> MessageHeader {
    let word = |index: usize| {
        let start = index * 4;
        u32::from_le_bytes([
            bytes[start],
            bytes[start + 1],
            bytes[start + 2],
            bytes[start + 3],
        ])
    };

    let opcode_word = word(1);

    MessageHeader {
        object_id: word(0),
        opcode: (opcode_word >> OPCODE_SHIFT) as u8,
        size: opcode_word & SIZE_MASK,
        seq: word(2),
        n_fds: word(3),
    }
}

/// Order of received fds, by index only.
///
/// The caller appends received fds to its own queue and reports them with
/// [`receive`](Self::receive); each decoded message claims its `n_fds`
/// with [`take`](Self::take), which yields their queue indices.
/// [`compact`](Self::compact) tells how many fds to drop from the queue
/// front once handled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FdCursor {
    /// Fds in the caller's queue.
    received: usize,
    /// Queue index of the first unclaimed fd.
    claimed: usize,
}

impl FdCursor {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `count` fds appended to the caller's queue. Fails with
    /// [`Error::TooLarge`] beyond [`MAX_FDS`] buffered fds.
    pub fn receive(&mut self, count: usize) -> Result<()> {
        let received = self
            .received
            .checked_add(count)
            .filter(|&received| received <= MAX_FDS)
            .ok_or(Error::TooLarge)?;

        self.received = received;

        Ok(())
    }

    /// Claims the fds of the next message. Fails with
    /// [`Error::Malformed`] when fewer unclaimed fds were received.
    pub fn take(&mut self, n_fds: u32) -> Result<Range<usize>> {
        let end = self
            .claimed
            .checked_add(n_fds as usize)
            .filter(|&end| end <= self.received)
            .ok_or(Error::Malformed("message claims more fds than received"))?;
        let range = self.claimed..end;

        self.claimed = end;

        Ok(range)
    }

    /// Received fds no message has claimed yet.
    pub fn unclaimed(&self) -> usize {
        self.received - self.claimed
    }

    /// Forgets claimed fds and returns how many the caller must remove
    /// from the front of its queue; later indices shift down by that much.
    pub fn compact(&mut self) -> usize {
        let claimed = self.claimed;

        self.received -= claimed;
        self.claimed = 0;

        claimed
    }
}
