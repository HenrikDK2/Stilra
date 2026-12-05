//! Receiving daemon messages: one reused buffer that accumulates partial
//! reads, and the fds that arrived with them in message order.

use std::io;
use std::ops::Range;
use std::os::fd::{BorrowedFd, OwnedFd};

use stilra_pipewire::frame::{self, FdCursor, Frame, HEADER_SIZE, MAX_PAYLOAD_SIZE};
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
pub(crate) enum Fill {
    /// Bytes arrived; decode, then read again.
    Data,
    /// The socket has nothing more for now.
    Drained,
}

/// Bytes and fds read from the daemon and not yet handled.
///
/// Invariant: `start <= filled <= buffer.len()`; `fds` holds the
/// [`FdCursor`]'s queue, an entry becomes `None` once taken.
pub(crate) struct Receiver {
    buffer: Vec<u8>,
    /// First byte of the next undecoded message.
    start: usize,
    /// End of the received bytes.
    filled: usize,
    cursor: FdCursor,
    /// Landing area of one `recvmsg`, moved into `fds` right after.
    incoming: Vec<OwnedFd>,
    fds: Vec<Option<OwnedFd>>,
}

impl Receiver {
    pub(crate) fn new() -> Self {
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
    pub(crate) fn fill(&mut self, socket: BorrowedFd<'_>) -> io::Result<Fill> {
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
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "PipeWire daemon closed the connection",
            ));
        }

        if received.fds_truncated {
            return Err(invalid_data("PipeWire daemon sent too many fds at once"));
        }

        self.filled += received.bytes;
        self.cursor
            .receive(self.incoming.len())
            .map_err(|_| invalid_data("PipeWire daemon queued too many fds"))?;
        self.fds.extend(self.incoming.drain(..).map(Some));

        Ok(Fill::Data)
    }

    /// The next complete message whose fds have arrived, with the queue
    /// range of its fds for [`take_fd`](Self::take_fd).
    pub(crate) fn next_frame(&mut self) -> io::Result<Option<(Frame<'_>, Range<usize>)>> {
        let pending = &self.buffer[self.start..self.filled];

        let Some(frame) = frame::decode(pending, MAX_PAYLOAD_SIZE)
            .map_err(|_| invalid_data("PipeWire message too large"))?
        else {
            return Ok(None);
        };

        let n_fds = frame.header.n_fds;

        // Fds travel no later than their message's first byte; wait for
        // the rest of a message whose fds were split over several sends.
        if self.cursor.unclaimed() < n_fds as usize {
            return Ok(None);
        }

        let fds = self
            .cursor
            .take(n_fds)
            .map_err(|_| invalid_data("PipeWire message claims missing fds"))?;

        self.start += frame.consumed;

        Ok(Some((frame, fds)))
    }

    /// Takes fd `index` of the message whose fds are `message_fds`.
    pub(crate) fn take_fd(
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
            .and_then(Option::take)
            .ok_or_else(|| invalid_data("fd already taken"))
    }

    /// Drops handled bytes and fds (closing fds no event took). Call only
    /// between messages: fd ranges handed out before become invalid.
    pub(crate) fn compact(&mut self) {
        self.buffer.copy_within(self.start..self.filled, 0);
        self.filled -= self.start;
        self.start = 0;

        let handled_fds = self.cursor.compact();

        self.fds.drain(..handled_fds);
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
