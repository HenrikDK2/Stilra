//! Encoded messages and the nonblocking send queue.
use super::{Authentication, Connection};
use crate::{Message, Value, invalid};
use std::{
    io::{self, Result, Write},
    os::fd::{AsFd, OwnedFd},
    sync::Arc,
};
use stilra_sys::{ancillary, secret::erase};

pub(super) struct Outgoing {
    sensitive: bool,
    bytes: Vec<u8>,
    fds: Vec<Arc<OwnedFd>>,
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        if self.sensitive {
            erase(&mut self.bytes);
        }
    }
}

impl From<Vec<u8>> for Outgoing {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            sensitive: false,
            bytes,
            fds: Vec::new(),
        }
    }
}

impl Connection {
    /// Assign the next serial, queue the message, and try to flush.
    pub fn send(&mut self, mut message: Message) -> Result<u32> {
        let serial = self.next_serial;
        message.serial = serial;

        if message.fds.len() > ancillary::MAX_FDS || !message.fds.is_empty() && !self.negotiate_fds
        {
            if self.sensitive {
                message.erase_body();
            }
            return Err(invalid());
        }

        let mut frame = Outgoing {
            sensitive: self.sensitive,
            bytes: Vec::new(),
            fds: Vec::new(),
        };
        let encoded = message.encode_into(&mut frame.bytes, self.sensitive);
        if self.sensitive {
            message.erase_body();
        }
        encoded?;
        self.pending.sent(serial, &message);
        frame.fds = message.fds;
        self.output.push_back(frame);
        self.next_serial = serial.wrapping_add(1).max(1);
        self.flush()?;

        Ok(serial)
    }

    pub fn request_name(&mut self, name: &str, flags: u32) -> Result<u32> {
        self.send(Message::bus(
            "RequestName",
            vec![Value::String(name.into()), Value::U32(flags)],
        ))
    }

    pub fn add_match(&mut self, rule: &str) -> Result<u32> {
        self.send(Message::bus("AddMatch", vec![Value::String(rule.into())]))
    }

    pub fn remove_match(&mut self, rule: &str) -> Result<u32> {
        self.send(Message::bus(
            "RemoveMatch",
            vec![Value::String(rule.into())],
        ))
    }

    /// Output is pending and not blocked waiting for the SASL reply.
    pub fn wants_write(&self) -> bool {
        !self.output.is_empty()
            && !matches!(
                self.authentication,
                Authentication::AwaitingReply | Authentication::AwaitingNegotiation
            )
    }

    /// Call on writable readiness while wants_write() is true.
    pub fn flush(&mut self) -> Result<()> {
        while self.wants_write() {
            let front = self.output.front().expect("output is pending");

            let bytes = &front.bytes[self.offset..];

            let written = if front.fds.is_empty() || self.offset != 0 {
                self.socket.write(bytes)
            } else if self.fd_enabled {
                let fds: Vec<_> = front.fds.iter().map(|fd| fd.as_fd()).collect();
                ancillary::send(&self.socket, bytes, &fds)
            } else {
                return Err(io::Error::other("D-Bus Unix FD negotiation rejected"));
            };

            match written {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => self.advance_output(written),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        Ok(())
    }

    /// Record `written` bytes of the front buffer and drop it once complete.
    fn advance_output(&mut self, written: usize) {
        self.offset += written;

        let front_length = self.output.front().map_or(0, |front| front.bytes.len());

        if self.offset != front_length {
            return;
        }

        self.output.pop_front();

        self.authentication = match self.authentication {
            Authentication::Writing => Authentication::AwaitingReply,
            Authentication::WritingNegotiation => Authentication::AwaitingNegotiation,
            state => state,
        };

        self.offset = 0
    }
}
