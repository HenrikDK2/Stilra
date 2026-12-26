//! Blocking raw X11 client for the journey stand-ins. It speaks only the requests the stand-ins
//! need and frames every packet as 32 bytes, plus the extra words of a reply.
//!
//! The protocol crate `libs/protocol/x11` keeps its request encoder private, so this client
//! carries its own framing until that crate exposes a raw request.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

pub const OP_CREATE_WINDOW: u8 = 1;
pub const OP_CHANGE_ATTRIBUTES: u8 = 2;
pub const OP_MAP_WINDOW: u8 = 8;
pub const OP_INTERN_ATOM: u8 = 16;
pub const OP_CHANGE_PROPERTY: u8 = 18;
pub const OP_GET_PROPERTY: u8 = 20;
pub const OP_SET_SELECTION_OWNER: u8 = 22;
pub const OP_CONVERT_SELECTION: u8 = 24;
pub const OP_SEND_EVENT: u8 = 25;
pub const OP_GET_INPUT_FOCUS: u8 = 43;
pub const OP_OPEN_FONT: u8 = 45;
pub const OP_CREATE_GLYPH_CURSOR: u8 = 94;
pub const OP_QUERY_EXTENSION: u8 = 98;

pub const ATOM_WM_CLASS: u32 = 67;
pub const ATOM_STRING: u32 = 31;
pub const ATOM_CARDINAL: u32 = 6;

/// Authority entry: protocol name and cookie.
pub type Auth = (Vec<u8>, Vec<u8>);

pub struct X {
    stream: UnixStream,
    deadline: Option<stilra_test::Deadline>,
    /// Events that arrived before a reply.
    events: VecDeque<[u8; 32]>,
    base: u32,
    ids: u32,
    pub root: u32,
    pub white: u32,
}

fn pad(mut data: Vec<u8>) -> Vec<u8> {
    data.resize(data.len().div_ceil(4) * 4, 0);
    data
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The authority entry for display `number` from an Xauthority file's bytes.
pub fn cookie(data: &[u8], number: u32) -> Auth {
    let mut at = 0;
    let field = |at: &mut usize| -> Option<Vec<u8>> {
        let length = u16::from_be_bytes([*data.get(*at)?, *data.get(*at + 1)?]) as usize;
        let value = data.get(*at + 2..*at + 2 + length)?.to_vec();
        *at += 2 + length;
        Some(value)
    };

    while at + 2 <= data.len() {
        at += 2;
        let mut fields = Vec::new();

        for _ in 0..4 {
            let Some(value) = field(&mut at) else {
                return Auth::default();
            };

            fields.push(value);
        }

        if fields[1].is_empty() || fields[1] == number.to_string().as_bytes() {
            return (fields[2].clone(), fields[3].clone());
        }
    }

    Auth::default()
}

impl X {
    /// Connects to `$DISPLAY` through `/tmp/.X11-unix` with the cookie in `$XAUTHORITY`.
    pub fn from_env() -> io::Result<Self> {
        let other = |text: &str| io::Error::other(text.to_string());
        let display = std::env::var("DISPLAY").map_err(|_| other("DISPLAY unset"))?;
        let number: u32 = display
            .split(':')
            .nth(1)
            .and_then(|rest| rest.split('.').next())
            .and_then(|digits| digits.parse().ok())
            .ok_or_else(|| other("DISPLAY has no number"))?;
        let auth = match std::env::var_os("XAUTHORITY") {
            Some(path) => cookie(&std::fs::read(path)?, number),
            None => Auth::default(),
        };

        Self::connect(Path::new(&format!("/tmp/.X11-unix/X{number}")), &auth)
    }

    pub fn connect(path: &Path, auth: &Auth) -> io::Result<Self> {
        let mut stream = UnixStream::connect(path)?;
        let (name, data) = auth;
        let mut setup = vec![b'l', 0];
        setup.extend(11u16.to_le_bytes());
        setup.extend(0u16.to_le_bytes());
        setup.extend((name.len() as u16).to_le_bytes());
        setup.extend((data.len() as u16).to_le_bytes());
        setup.extend([0, 0]);
        setup.extend(pad(name.clone()));
        setup.extend(pad(data.clone()));
        stream.write_all(&setup)?;

        let mut head = [0u8; 8];
        stream.read_exact(&mut head)?;

        if head[0] != 1 {
            return Err(io::Error::other("X11 setup refused"));
        }

        let mut body = vec![0u8; u16::from_le_bytes([head[6], head[7]]) as usize * 4];
        stream.read_exact(&mut body)?;
        let vendor = u16::from_le_bytes([body[16], body[17]]) as usize;
        let screen = 32 + vendor.div_ceil(4) * 4 + 8 * body[21] as usize;

        Ok(Self {
            base: word(&body, 4),
            root: word(&body, screen),
            white: word(&body, screen + 8),
            stream,
            deadline: None,
            events: VecDeque::new(),
            ids: 0,
        })
    }

    pub fn new_id(&mut self) -> u32 {
        self.ids += 1;
        self.base + self.ids
    }

    /// Sends one request: opcode, one data byte, then the padded body.
    pub fn request(&mut self, opcode: u8, data: u8, body: &[u8]) -> io::Result<()> {
        let body = pad(body.to_vec());
        let mut packet = vec![opcode, data];
        packet.extend((1 + body.len() as u16 / 4).to_le_bytes());
        packet.extend(body);

        if let Some(end) = self.deadline {
            let left = end.remaining();
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }

            self.stream.set_write_timeout(Some(left))?;
        }
        self.stream.write_all(&packet)
    }

    /// The next 32-byte packet, first those that came before a reply; a reply's extra words
    /// are discarded.
    pub fn read32(&mut self) -> io::Result<[u8; 32]> {
        match self.events.pop_front() {
            Some(event) => Ok(event),
            None => self.read_packet(),
        }
    }

    pub(crate) fn deadline(&mut self, end: stilra_test::Deadline) {
        self.deadline = Some(end);
    }

    fn read_exact(&mut self, mut bytes: &mut [u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            if let Some(end) = self.deadline {
                let left = end.remaining();
                if left.is_zero() {
                    return Err(io::ErrorKind::TimedOut.into());
                }

                self.stream.set_read_timeout(Some(left))?;
            }

            let read = self.stream.read(bytes)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }

            bytes = &mut bytes[read..];
        }
        Ok(())
    }

    // GetProperty requests at most 0x10_0000 words. Bound replies before allocating.
    fn payload(&mut self, head: &[u8; 32]) -> io::Result<Vec<u8>> {
        let words = word(head, 4);
        if words > 0x10_0000 {
            return Err(io::Error::other("oversized X11 reply"));
        }

        let mut data = vec![0; words as usize * 4];
        self.read_exact(&mut data)?;
        Ok(data)
    }

    fn read_packet(&mut self) -> io::Result<[u8; 32]> {
        let mut packet = [0u8; 32];
        self.read_exact(&mut packet)?;

        if packet[0] == 1 || packet[0] == 35 {
            self.payload(&packet)?;
        }

        Ok(packet)
    }

    /// The next reply; events before it wait for [`Self::read32`]. An X error packet fails
    /// the call.
    pub fn reply(&mut self) -> io::Result<[u8; 32]> {
        loop {
            let packet = self.read_packet()?;

            match packet[0] {
                1 => return Ok(packet),
                0 => return Err(io::Error::other(format!("X error {}", packet[1]))),
                _ => self.events.push_back(packet),
            }
        }
    }

    fn counted_name(name: &str) -> Vec<u8> {
        let mut body = (name.len() as u16).to_le_bytes().to_vec();
        body.extend([0, 0]);
        body.extend(name.as_bytes());

        body
    }

    pub fn atom(&mut self, name: &str) -> io::Result<u32> {
        self.request(OP_INTERN_ATOM, 0, &Self::counted_name(name))?;

        Ok(word(&self.reply()?, 8))
    }

    /// `(present, major opcode)` of an extension.
    pub fn extension(&mut self, name: &str) -> io::Result<(bool, u8)> {
        self.request(OP_QUERY_EXTENSION, 0, &Self::counted_name(name))?;
        let reply = self.reply()?;

        Ok((reply[8] == 1, reply[9]))
    }

    /// CreateWindow, InputOutput, copied depth and visual, with value-mask `mask` and `values`.
    pub fn create_window(
        &mut self,
        id: u32,
        parent: u32,
        (width, height): (u16, u16),
        mask: u32,
        values: &[u32],
    ) -> io::Result<()> {
        let mut body = Vec::new();
        body.extend(id.to_le_bytes());
        body.extend(parent.to_le_bytes());
        body.extend([0, 0, 0, 0]);
        body.extend(width.to_le_bytes());
        body.extend(height.to_le_bytes());
        body.extend(0u16.to_le_bytes());
        body.extend(1u16.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend(mask.to_le_bytes());

        for value in values {
            body.extend(value.to_le_bytes());
        }

        self.request(OP_CREATE_WINDOW, 0, &body)
    }

    pub fn property(
        &mut self,
        window: u32,
        name: u32,
        kind: u32,
        format: u8,
        value: &[u8],
    ) -> io::Result<()> {
        let mut body = Vec::new();

        for word in [window, name, kind] {
            body.extend(word.to_le_bytes());
        }

        body.extend([format, 0, 0, 0]);
        body.extend(((value.len() / (format as usize / 8)) as u32).to_le_bytes());
        body.extend(value);

        self.request(OP_CHANGE_PROPERTY, 0, &body)
    }

    /// WM_CLASS `label\0label\0` on `window`.
    pub fn set_class(&mut self, window: u32, label: &str) -> io::Result<()> {
        let value = format!("{label}\0{label}\0");

        self.property(window, ATOM_WM_CLASS, ATOM_STRING, 8, value.as_bytes())
    }

    pub fn map(&mut self, window: u32) -> io::Result<()> {
        self.request(OP_MAP_WINDOW, 0, &window.to_le_bytes())
    }

    /// Bounds every later read; a read that times out fails with `WouldBlock`/`TimedOut`.
    pub fn set_read_timeout(&mut self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(timeout)
    }

    /// Value bytes of property `name` on `window` (GetProperty, any type, deleted when
    /// `delete`), with its type atom; `None` when the property does not exist.
    pub fn property_value(
        &mut self,
        window: u32,
        name: u32,
        delete: bool,
    ) -> io::Result<Option<(u32, Vec<u8>)>> {
        let mut body = Vec::new();

        for word in [window, name, 0, 0, 0x10_0000] {
            body.extend(word.to_le_bytes());
        }

        self.request(OP_GET_PROPERTY, u8::from(delete), &body)?;

        let (head, mut extra) = self.whole_reply()?;
        let kind = word(&head, 8);
        extra.truncate(word(&head, 16) as usize * (head[1] as usize / 8));

        Ok((kind != 0).then_some((kind, extra)))
    }

    /// The next reply and what follows its first 32 bytes; events before it wait for
    /// [`Self::read32`]. An X error packet fails the call.
    pub fn whole_reply(&mut self) -> io::Result<([u8; 32], Vec<u8>)> {
        loop {
            let mut head = [0u8; 32];
            self.read_exact(&mut head)?;
            let mut extra = Vec::new();

            if head[0] == 1 || head[0] == 35 {
                extra = self.payload(&head)?;
            }

            match head[0] {
                0 => return Err(io::Error::other(format!("X error {}", head[1]))),
                1 => return Ok((head, extra)),
                _ => self.events.push_back(head),
            }
        }
    }

    /// GetInputFocus round trip: every earlier request has been handled when it returns.
    pub fn sync(&mut self) -> io::Result<()> {
        self.request(OP_GET_INPUT_FOCUS, 0, &[])?;
        self.reply().map(|_| ())
    }
}

#[cfg(test)]
mod tests;
