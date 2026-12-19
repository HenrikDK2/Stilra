//! Receiving daemon messages: one reused buffer that accumulates partial
//! reads, and the fds that arrived with them in message order.

use std::io;
use std::ops::Range;
use std::os::fd::{BorrowedFd, OwnedFd};

use crate::frame::{self, FdCursor, Frame, HEADER_SIZE, MAX_PAYLOAD_SIZE};
use stilra_sys::ancillary;

use super::invalid_data;

/// Starting receive buffer; it doubles while one message does not fit.
const INITIAL_BUFFER_SIZE: usize = 16 * 1024;

/// Largest buffer: one message of the largest payload.
const MAX_BUFFER_SIZE: usize = HEADER_SIZE + MAX_PAYLOAD_SIZE;

/// Fd queue capacity reserved up front; daemon messages carry at most two
/// fds each, so this covers many queued messages without growing.
const INITIAL_FD_CAPACITY: usize = 64;

/// Result of one [`Receiver::fill`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fill {
    /// Bytes arrived; decode, then read again.
    Data,
    /// The socket has nothing more for now.
    Drained,
}

/// Bytes and fds read from the daemon and not yet handled.
///
/// Invariant: `start <= filled <= buffer.len()`; `fds` holds the
/// [`FdCursor`]'s queue, storing `(arrival_offset, Option<OwnedFd>)` where
/// `arrival_offset` is the buffer offset of the `recvmsg` that delivered the
/// fd, and the fd becomes `None` once taken.
pub(super) struct Receiver {
    buffer: Vec<u8>,
    /// First byte of the next undecoded message.
    start: usize,
    /// End of the received bytes.
    filled: usize,
    cursor: FdCursor,
    /// Landing area of one `recvmsg`, moved into `fds` right after.
    incoming: Vec<OwnedFd>,
    fds: Vec<(usize, Option<OwnedFd>)>,
}

impl Receiver {
    pub(super) fn new() -> Self {
        Self {
            buffer: vec![0; INITIAL_BUFFER_SIZE],
            start: 0,
            filled: 0,
            cursor: FdCursor::new(),
            incoming: Vec::with_capacity(ancillary::MAX_FDS),
            fds: Vec::with_capacity(INITIAL_FD_CAPACITY),
        }
    }

    /// Reads once from `socket`. End of stream and read errors are
    /// errors; `WouldBlock` is [`Fill::Drained`].
    pub(super) fn fill(&mut self, socket: BorrowedFd<'_>) -> io::Result<Fill> {
        self.make_room()?;

        let received =
            match ancillary::recv(socket, &mut self.buffer[self.filled..], &mut self.incoming) {
                Ok(received) => received,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(Fill::Drained);
                }
                Err(error) => return Err(error),
            };

        if received.bytes == 0 {
            self.incoming.clear();
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "PipeWire daemon closed the connection",
            ));
        }

        if received.fds_truncated {
            self.incoming.clear();
            return Err(invalid_data("PipeWire daemon sent too many fds at once"));
        }

        if self.cursor.receive(self.incoming.len()).is_err() {
            self.incoming.clear();
            return Err(invalid_data("PipeWire daemon queued too many fds"));
        }

        let arrival_offset = self.filled;
        self.filled += received.bytes;
        self.fds
            .extend(self.incoming.drain(..).map(|fd| (arrival_offset, Some(fd))));

        Ok(Fill::Data)
    }

    /// The next complete message whose fds arrived within its byte range,
    /// with the queue range of its fds for [`take_fd`](Self::take_fd).
    pub(super) fn next_frame(&mut self) -> io::Result<Option<(Frame<'_>, Range<usize>)>> {
        let pending = &self.buffer[self.start..self.filled];

        let Some(frame) = frame::decode(pending, MAX_PAYLOAD_SIZE)
            .map_err(|_| invalid_data("PipeWire message too large"))?
        else {
            return Ok(None);
        };

        let n_fds = frame.header.n_fds;
        let frame_end = self.start + frame.consumed;

        // Fds travel no later than their message's bytes (even when split over
        // multiple sends, each send carries at least one byte of the message).
        // Once all bytes of the frame have arrived, missing fds or fds that
        // arrived with a later message are a protocol error — never wait and
        // steal a subsequent message's fds.
        let claimed_start = self.fds.len() - self.cursor.unclaimed();
        let claimed_end = claimed_start
            .checked_add(n_fds as usize)
            .filter(|&end| end <= self.fds.len())
            .ok_or_else(|| invalid_data("PipeWire message claims missing fds"))?;

        if self.fds[claimed_start..claimed_end]
            .iter()
            .any(|&(arrival_offset, _)| arrival_offset >= frame_end)
        {
            return Err(invalid_data("PipeWire message claims missing fds"));
        }

        let fds = self
            .cursor
            .take(n_fds)
            .map_err(|_| invalid_data("PipeWire message claims missing fds"))?;

        self.start = frame_end;

        Ok(Some((frame, fds)))
    }

    /// Takes fd `index` of the message whose fds are `message_fds`.
    pub(super) fn take_fd(
        &mut self,
        message_fds: &Range<usize>,
        index: usize,
    ) -> io::Result<OwnedFd> {
        let position = message_fds
            .start
            .checked_add(index)
            .filter(|position| *position < message_fds.end)
            .ok_or_else(|| invalid_data("fd index outside its message"))?;

        self.fds
            .get_mut(position)
            .and_then(|(_, fd)| fd.take())
            .ok_or_else(|| invalid_data("fd already taken"))
    }

    /// Drops handled bytes and fds (closing fds no event took). Call only
    /// between messages: fd ranges handed out before become invalid.
    pub(super) fn compact(&mut self) {
        let shift = self.start;
        self.buffer.copy_within(self.start..self.filled, 0);
        self.filled -= shift;
        self.start = 0;

        let handled_fds = self.cursor.compact();

        self.fds.drain(..handled_fds);
        for (arrival_offset, _) in &mut self.fds {
            *arrival_offset = arrival_offset.saturating_sub(shift);
        }
    }

    /// Ensures free space for the next read: compacts, then grows when a
    /// single message fills the whole buffer.
    fn make_room(&mut self) -> io::Result<()> {
        if self.filled < self.buffer.len() {
            return Ok(());
        }

        self.compact();

        if self.filled < self.buffer.len() {
            return Ok(());
        }

        if self.buffer.len() >= MAX_BUFFER_SIZE {
            return Err(invalid_data("PipeWire message too large"));
        }

        let grown = (self.buffer.len() * 2).min(MAX_BUFFER_SIZE);

        self.buffer.resize(grown, 0);

        Ok(())
    }
}

#[cfg(test)]
mod tests;
