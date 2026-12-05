//! Sending the client node's outbox: partial sends, fd passing.
//!
//! Fds travel no later than the first byte of the message that names
//! them, at most [`MAX_FDS_PER_SEND`] per `sendmsg`. A message naming
//! more fds than one call carries is sent one byte per call until its
//! remaining fds fit: the daemon cannot decode it before its last byte,
//! by which time every fd has arrived.

use std::io;
use std::os::fd::BorrowedFd;

use stilra_pipewire::frame::{self, MAX_FDS_PER_SEND, MAX_PAYLOAD_SIZE};
use stilra_pipewire::node::Outbox;
use stilra_sys::ancillary;

use super::invalid_data;
use super::slot_fds::SlotFds;

/// Progress through the outbox. The outbox keeps growing while a send is
/// partial; it is cleared once every byte and fd went out.
#[derive(Debug, Default)]
pub(crate) struct Sender {
    sent_bytes: usize,
    sent_fds: usize,
    /// Every message starting before this offset has its fds assigned to
    /// a send (sent, or owed to the next send).
    fd_boundary: usize,
    /// Fds of the messages before `fd_boundary`.
    assigned_fds: usize,
    /// The socket refused bytes; watch it for writability.
    wants_write: bool,
}

/// One `sendmsg`: bytes up to `end` with the next `fds` fds.
struct Chunk {
    end: usize,
    fds: usize,
}

impl Sender {
    pub(crate) fn wants_write(&self) -> bool {
        self.wants_write
    }

    /// Sends as much of `outbox` as the socket takes. `WouldBlock` keeps
    /// the rest and sets [`wants_write`](Self::wants_write).
    pub(crate) fn flush(
        &mut self,
        socket: BorrowedFd<'_>,
        outbox: &mut Outbox,
        slot_fds: &mut SlotFds,
    ) -> io::Result<()> {
        self.wants_write = false;

        while self.sent_bytes < outbox.bytes.len() {
            let chunk = self.plan(outbox)?;
            let tokens = &outbox.fds[self.sent_fds..self.sent_fds + chunk.fds];

            // Unused entries keep the socket fd as filler; only the
            // first `chunk.fds` are sent.
            let mut attached = [socket; MAX_FDS_PER_SEND];

            for (slot, token) in attached.iter_mut().zip(tokens) {
                *slot = slot_fds
                    .get(*token)
                    .ok_or_else(|| invalid_data("outbox names an unknown fd token"))?;
            }

            let bytes = &outbox.bytes[self.sent_bytes..chunk.end];

            match ancillary::send(socket, bytes, &attached[..chunk.fds]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(sent) => {
                    self.sent_bytes += sent;
                    self.sent_fds += chunk.fds;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.wants_write = true;
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }

        if self.sent_fds != outbox.fds.len() {
            return Err(invalid_data("outbox holds fds no message names"));
        }

        outbox.clear();
        *self = Self::default();
        slot_fds.release_retired();

        Ok(())
    }

    /// Picks the next send: the bytes up to the last message whose fds
    /// still fit beside the fds owed, or one byte of an oversized message.
    fn plan(&mut self, outbox: &Outbox) -> io::Result<Chunk> {
        let mut owed = self.assigned_fds - self.sent_fds;

        while owed <= MAX_FDS_PER_SEND && self.fd_boundary < outbox.bytes.len() {
            let message = frame::decode(&outbox.bytes[self.fd_boundary..], MAX_PAYLOAD_SIZE)
                .map_err(|_| invalid_data("outbox holds a malformed message"))?
                .ok_or_else(|| invalid_data("outbox holds a partial message"))?;
            let message_fds = message.header.n_fds as usize;
            let already_planned = self.fd_boundary > self.sent_bytes;

            if owed + message_fds > MAX_FDS_PER_SEND && already_planned {
                break;
            }

            owed += message_fds;
            self.assigned_fds += message_fds;
            self.fd_boundary += message.consumed;
        }

        if self.assigned_fds > outbox.fds.len() {
            return Err(invalid_data("outbox message names missing fds"));
        }

        if owed > MAX_FDS_PER_SEND {
            return Ok(Chunk {
                end: self.sent_bytes + 1,
                fds: MAX_FDS_PER_SEND,
            });
        }

        Ok(Chunk {
            end: self.fd_boundary,
            fds: owed,
        })
    }
}
