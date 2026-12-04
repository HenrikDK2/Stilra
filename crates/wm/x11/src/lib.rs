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
pub mod wm;
pub use events::*;
pub use requests::*;
fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid X11 packet or length")
}

fn short(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

fn pad(n: usize) -> usize {
    n.div_ceil(4) * 4
}

#[derive(Debug)]
pub struct Visual {
    pub depth: u8,
    pub id: u32,
    pub class: u8,
    pub rgb_masks: [u32; 3],
}

#[derive(Debug)]
pub struct Screen {
    pub root: u32,
    pub root_visual: u32,
    pub depth: u8,
    pub visuals: Vec<Visual>,
}

#[derive(Debug)]
pub struct Setup {
    pub resource_base: u32,
    pub resource_mask: u32,
    pub max_request_words: u16,
    pub screens: Vec<Screen>,
}

impl Setup {
    #[expect(
        clippy::many_single_char_names,
        reason = "quality backlog: rename local bindings"
    )]
    fn parse(b: &[u8]) -> io::Result<Self> {
        if b.len() < 40 || short(b, 2) != 11 {
            return Err(bad());
        }
        let mut i = 40 + pad(short(b, 24) as usize) + 8 * b[29] as usize;
        let mut screens = Vec::new();
        for _ in 0..b[28] {
            let s = b.get(i..i + 40).ok_or_else(bad)?;
            i += 40;
            let mut visuals = Vec::new();
            for _ in 0..s[39] {
                let d = b.get(i..i + 8).ok_or_else(bad)?;
                i += 8;
                for _ in 0..short(d, 2) {
                    let v = b.get(i..i + 24).ok_or_else(bad)?;
                    i += 24;
                    visuals.push(Visual {
                        depth: d[0],
                        id: word(v, 0),
                        class: v[4],
                        rgb_masks: [word(v, 8), word(v, 12), word(v, 16)],
                    });
                }
            }
            screens.push(Screen {
                root: word(s, 0),
                root_visual: word(s, 32),
                depth: s[38],
                visuals,
            });
        }
        if i != b.len() || screens.is_empty() {
            return Err(bad());
        }
        Ok(Self {
            resource_base: word(b, 12),
            resource_mask: word(b, 16),
            max_request_words: short(b, 26),
            screens,
        })
    }
}

pub struct Connection {
    stream: UnixStream,
    rx: Vec<u8>,
    read_scratch: Box<[u8; 8192]>,
    start: usize,
    tx: Vec<u8>,
    sent: usize,
    setup: Option<Setup>,
    id: u64,
    seq: u16,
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
            b"MIT-MAGIC-COOKIE-1".as_slice()
        } else {
            &[]
        };
        let cookie = cookie.unwrap_or_default();
        let len = u16::try_from(cookie.len()).map_err(|_| bad())?;
        let mut tx = Vec::with_capacity(4096);
        tx.extend_from_slice(&[b'l', 0, 11, 0, 0, 0, name.len() as u8, 0]);
        tx.extend(len.to_le_bytes());
        tx.extend([0, 0]);
        tx.extend(name);
        tx.resize(12 + pad(name.len()), 0);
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
        let s = self.setup.as_ref()?;
        let mut mask = s.resource_mask;
        let mut n = self.id;
        if n >= 1u64 << mask.count_ones() {
            return None;
        }
        let mut id = s.resource_base;
        while mask != 0 {
            if n & 1 != 0 {
                id |= mask.isolate_lowest_one()
            }
            mask &= mask - 1;
            n >>= 1;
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
                Ok(n) => self.sent += n,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    self.tx.drain(..self.sent);
                    self.sent = 0;
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        self.tx.clear();
        self.sent = 0;
        Ok(())
    }

    /// Reads one chunk. Drain next_packet between reads. WouldBlock ends an edge-triggered drain.
    pub fn read(&mut self) -> io::Result<usize> {
        if self.start != 0 {
            self.rx.drain(..self.start);
            self.start = 0;
        }
        let n = self.stream.read(self.read_scratch.as_mut_slice())?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.rx.extend_from_slice(&self.read_scratch[..n]);
        Ok(n)
    }

    pub fn next_packet(&mut self) -> io::Result<Option<Packet<'_>>> {
        let b = &self.rx[self.start..];
        if b.len() < 8 {
            return Ok(None);
        }
        let setup = self.setup.is_none();
        let tag = b[0] & 127;
        let len = if setup {
            8 + 4 * short(b, 6) as usize
        } else if tag == 1 || tag == 35 {
            32usize
                .checked_add((word(b, 4) as usize).checked_mul(4).ok_or_else(bad)?)
                .ok_or_else(bad)?
        } else {
            32
        };
        if len > 64 * 1024 * 1024 {
            return Err(bad());
        }
        let Some(b) = b.get(..len) else {
            return Ok(None);
        };
        self.start += len;
        if setup {
            if b[0] != 1 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    String::from_utf8_lossy(b.get(8..8 + b[1] as usize).unwrap_or_default())
                        .into_owned(),
                ));
            }
            self.setup = Some(Setup::parse(b)?);
            return Ok(Some(Packet::Ready));
        }
        Ok(Some(decode(b, self.fixes_event)))
    }

    fn request(&mut self, op: u8, arg: u8, words: &[u32], extra: &[u8]) -> io::Result<u16> {
        let count = 1 + words.len() + extra.len().div_ceil(4);
        if count > self.setup.as_ref().ok_or_else(bad)?.max_request_words as usize {
            return Err(bad());
        }
        self.tx.extend([op, arg]);
        self.tx.extend((count as u16).to_le_bytes());
        for x in words {
            self.tx.extend(x.to_le_bytes())
        }
        self.tx.extend(extra);
        self.tx
            .resize(self.tx.len() + pad(extra.len()) - extra.len(), 0);
        self.seq = self.seq.wrapping_add(1);
        Ok(self.seq)
    }
}
