#![forbid(unsafe_code)]
//! Little-endian X11 client. Flush on writable readiness, read on readable
//! readiness, then drain packets. Reply views borrow the receive buffer.
//! Sequences are 16-bit wire values. Retire outstanding replies before reusing
//! their sequence numbers. Synchronize with a reply-producing request as needed.
use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
};

mod events;
mod requests;
mod setup;
pub mod wm;
pub use events::*;
pub use requests::*;
pub use setup::*;

/// Auth protocol name sent when a cookie is supplied.
const AUTH_PROTOCOL_NAME: &[u8] = b"MIT-MAGIC-COOKIE-1";

/// Setup request header: little-endian byte order marker and protocol 11.0.
const BYTE_ORDER_LITTLE_ENDIAN: u8 = b'l';
const SETUP_REQUEST_PROTOCOL_MAJOR: u8 = 11;
const SETUP_REQUEST_HEADER_LEN: usize = 12;

/// Setup reply status byte for success.
const SETUP_STATUS_SUCCESS: u8 = 1;
const SETUP_REPLY_PREFIX_LEN: usize = 8;

/// Packet codes whose length field counts extra words: replies and GenericEvent.
const CODE_REPLY: u8 = 1;
const CODE_GENERIC_EVENT: u8 = 35;
const PACKET_BASE_LEN: usize = 32;

/// Largest accepted packet, guarding against corrupt length fields.
const MAX_PACKET_LEN: usize = 64 * 1024 * 1024;

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid X11 packet or length")
}

fn short(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn pad(n: usize) -> usize {
    n.div_ceil(4) * 4
}

/// Nonblocking X11 connection owning the socket and both byte queues.
pub struct Connection {
    stream: UnixStream,
    /// Received bytes. Unconsumed data starts at `start`.
    rx: Vec<u8>,
    read_scratch: Box<[u8; 8192]>,
    start: usize,
    /// Queued requests. Bytes before `sent` are already written.
    tx: Vec<u8>,
    sent: usize,
    /// Set once the setup reply is parsed.
    setup: Option<Setup>,
    /// Count of resource ids handed out by `allocate_id`.
    id: u64,
    /// Sequence of the last queued request, wrapping at 16 bits.
    seq: u16,
    /// First XFixes event code, once selection input is selected.
    fixes_event: Option<u8>,
}

impl AsFd for Connection {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}

impl Connection {
    /// Queues the setup handshake. A cookie of None selects unauthenticated setup.
    pub fn new(stream: UnixStream, cookie: Option<&[u8]>) -> io::Result<Self> {
        stream.set_nonblocking(true)?;

        let name = if cookie.is_some() {
            AUTH_PROTOCOL_NAME
        } else {
            &[]
        };
        let cookie = cookie.unwrap_or_default();
        let cookie_len = u16::try_from(cookie.len()).map_err(|_| bad())?;

        let mut tx = Vec::with_capacity(4096);
        tx.extend_from_slice(&[
            BYTE_ORDER_LITTLE_ENDIAN,
            0,
            SETUP_REQUEST_PROTOCOL_MAJOR,
            0,
            0,
            0,
            name.len() as u8,
            0,
        ]);
        tx.extend(cookie_len.to_le_bytes());
        tx.extend([0, 0]);
        tx.extend(name);
        tx.resize(SETUP_REQUEST_HEADER_LEN + pad(name.len()), 0);
        tx.extend(cookie);
        tx.resize(pad(tx.len()), 0);

        Ok(Self {
            stream,
            tx,
            sent: 0,
            rx: Vec::with_capacity(8192),
            read_scratch: Box::new([0; 8192]),
            start: 0,
            setup: None,
            id: 0,
            seq: 0,
            fixes_event: None,
        })
    }

    pub fn setup(&self) -> Option<&Setup> {
        self.setup.as_ref()
    }

    pub fn allocate_id(&mut self) -> Option<u32> {
        let setup = self.setup.as_ref()?;
        let mut mask = setup.resource_mask;
        let mut remaining_bits = self.id;

        if remaining_bits >= 1u64 << mask.count_ones() {
            return None;
        }

        // Spread the counter's bits over the set bits of the resource mask.
        let mut id = setup.resource_base;

        while mask != 0 {
            if remaining_bits & 1 != 0 {
                id |= mask.isolate_lowest_one()
            }

            mask &= mask - 1;
            remaining_bits >>= 1;
        }

        self.id += 1;

        Some(id)
    }

    pub fn wants_write(&self) -> bool {
        self.sent < self.tx.len()
    }

    pub fn flush(&mut self) -> io::Result<()> {
        while self.wants_write() {
            match self.stream.write(&self.tx[self.sent..]) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(written) => self.sent += written,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    self.tx.drain(..self.sent);
                    self.sent = 0;
                    return Ok(());
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }

        self.tx.clear();
        self.sent = 0;

        Ok(())
    }

    /// Reads one chunk. Drain next_packet between reads. WouldBlock ends an edge-triggered drain.
    pub fn read(&mut self) -> io::Result<usize> {
        if self.start == self.rx.len() {
            self.rx.clear();
            self.start = 0;
        } else if self.start >= self.rx.len() / 2
            || (self.start > 0 && self.rx.capacity() - self.rx.len() < self.read_scratch.len())
        {
            self.rx.drain(..self.start);
            self.start = 0;
        }

        let read_len = loop {
            match self.stream.read(self.read_scratch.as_mut_slice()) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                result => break result?,
            }
        };

        if read_len == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }

        self.rx.extend_from_slice(&self.read_scratch[..read_len]);

        Ok(read_len)
    }

    pub fn next_packet(&mut self) -> io::Result<Option<Packet<'_>>> {
        let pending = &self.rx[self.start..];

        if pending.len() < SETUP_REPLY_PREFIX_LEN {
            return Ok(None);
        }

        let awaiting_setup = self.setup.is_none();
        let len = Self::packet_len(pending, awaiting_setup)?;

        if len > MAX_PACKET_LEN {
            return Err(bad());
        }

        let Some(packet) = pending.get(..len) else {
            return Ok(None);
        };

        self.start += len;

        if awaiting_setup {
            self.setup = Some(Self::parse_setup_reply(packet)?);

            return Ok(Some(Packet::Ready));
        }

        Ok(Some(decode(packet, self.fixes_event)))
    }

    /// Total length in bytes of the packet starting at `pending`.
    fn packet_len(pending: &[u8], awaiting_setup: bool) -> io::Result<usize> {
        if awaiting_setup {
            return Ok(SETUP_REPLY_PREFIX_LEN + 4 * short(pending, 6) as usize);
        }

        let code = pending[0] & 127;

        if code != CODE_REPLY && code != CODE_GENERIC_EVENT {
            return Ok(PACKET_BASE_LEN);
        }

        let extra_bytes = (word(pending, 4) as usize).checked_mul(4).ok_or_else(bad)?;

        PACKET_BASE_LEN.checked_add(extra_bytes).ok_or_else(bad)
    }

    /// Parses the setup reply, turning a refusal into PermissionDenied.
    fn parse_setup_reply(packet: &[u8]) -> io::Result<Setup> {
        if packet[0] != SETUP_STATUS_SUCCESS {
            let reason_len = packet[1] as usize;
            let reason = packet
                .get(SETUP_REPLY_PREFIX_LEN..SETUP_REPLY_PREFIX_LEN + reason_len)
                .unwrap_or_default();

            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                String::from_utf8_lossy(reason).into_owned(),
            ));
        }

        Setup::parse(packet)
    }

    /// Queues one request: opcode, one-byte argument, 32-bit words, then
    /// padded trailing bytes. Returns its sequence number.
    fn request(&mut self, opcode: u8, arg: u8, words: &[u32], extra: &[u8]) -> io::Result<u16> {
        let length_in_words = 1 + words.len() + extra.len().div_ceil(4);
        let max_words = self.setup.as_ref().ok_or_else(bad)?.max_request_words as usize;

        if length_in_words > max_words {
            return Err(bad());
        }

        self.tx.extend([opcode, arg]);
        self.tx.extend((length_in_words as u16).to_le_bytes());

        for word in words {
            self.tx.extend(word.to_le_bytes())
        }

        self.tx.extend(extra);
        self.tx
            .resize(self.tx.len() + pad(extra.len()) - extra.len(), 0);
        self.seq = self.seq.wrapping_add(1);

        Ok(self.seq)
    }

    /// Queues one request whose body is already 32-bit words, avoiding a temporary byte `Vec`.
    fn request_words(
        &mut self,
        opcode: u8,
        arg: u8,
        header: &[u32],
        body: &[u32],
    ) -> io::Result<u16> {
        let length_in_words = 1usize
            .checked_add(header.len())
            .and_then(|n| n.checked_add(body.len()))
            .ok_or_else(bad)?;
        let max_words = self.setup.as_ref().ok_or_else(bad)?.max_request_words as usize;

        if length_in_words > max_words {
            return Err(bad());
        }

        self.tx.reserve(length_in_words * 4);
        self.tx.extend([opcode, arg]);
        self.tx.extend((length_in_words as u16).to_le_bytes());

        for word in header.iter().chain(body) {
            self.tx.extend(word.to_le_bytes());
        }

        self.seq = self.seq.wrapping_add(1);

        Ok(self.seq)
    }
}
