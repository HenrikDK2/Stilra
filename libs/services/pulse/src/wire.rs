use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;

/// Tag bytes that prefix each value in the Pulse tagstruct encoding.
pub(super) const TAG_U32: u8 = b'L';
pub(super) const TAG_STRING: u8 = b't';
pub(super) const TAG_NULL: u8 = b'N';
pub(super) const TAG_BLOB: u8 = b'x';
pub(super) const TAG_CHANNEL_MAP: u8 = b'm';
pub(super) const TAG_VOLUME: u8 = b'v';
pub(super) const TAG_PROPLIST: u8 = b'P';
pub(super) const TAG_TRUE: u8 = b'1';
pub(super) const TAG_FALSE: u8 = b'0';
pub(super) const TAG_SAMPLE_SPEC: u8 = b'a';
pub(super) const TAG_USEC: u8 = b'U';

/// Encoded sizes of sample specs and microsecond values.
pub(super) const SAMPLE_SPEC_LEN: usize = 6;
pub(super) const USEC_LEN: usize = 8;

/// Packet frame: length, channel, 8 byte offset, flags.
const FRAME_HEADER_LEN: usize = 20;
const FRAME_CHANNEL_CONTROL: [u8; 4] = [0xff; 4];
const FRAME_FLAGS_NONE: [u8; 4] = [0; 4];
/// Length of the frame header up to the channel field.
const FRAME_HEADER_PREFIX_LEN: usize = 12;
const MAX_PACKET_LEN: usize = 16 * 1024 * 1024;
const READ_CHUNK_LEN: usize = 8192;

/// Bytes of the two leading tagged numbers (command and tag) inside every packet.
const COMMAND_PREFIX_LEN: usize = 10;
const MAX_VOLUME_CHANNELS: u8 = 32;

pub(super) fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}

pub(super) fn number(out: &mut Vec<u8>, value: u32) {
    out.push(TAG_U32);
    out.extend(value.to_be_bytes())
}

pub(super) fn string(out: &mut Vec<u8>, value: &str) {
    out.push(TAG_STRING);
    out.extend(value.bytes());

    out.push(0)
}

pub(super) fn blob(out: &mut Vec<u8>, value: &[u8]) {
    out.push(TAG_BLOB);
    out.extend((value.len() as u32).to_be_bytes());

    out.extend(value)
}

/// Cursor over the tagged values of one packet; every read consumes bytes.
pub(super) struct Fields<'a>(pub &'a [u8]);
impl<'a> Fields<'a> {
    fn take(&mut self, length: usize) -> io::Result<&'a [u8]> {
        let (item, rest) = self.0.split_at_checked(length).ok_or_else(invalid)?;
        self.0 = rest;

        Ok(item)
    }

    fn byte(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }

    /// Fails unless the next byte equals `expected`.
    pub fn tag(&mut self, expected: u8) -> io::Result<()> {
        if self.byte()? != expected {
            return Err(invalid());
        }

        Ok(())
    }

    fn raw(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(
            self.take(4)?.try_into().expect("four bytes"),
        ))
    }

    pub fn num(&mut self) -> io::Result<u32> {
        self.tag(TAG_U32)?;
        self.raw()
    }

    pub fn text(&mut self) -> io::Result<Option<&'a str>> {
        match self.byte()? {
            TAG_NULL => Ok(None),
            TAG_STRING => {
                let end = self.0.iter().position(|b| *b == 0).ok_or_else(invalid)?;
                let bytes = self.take(end + 1)?;
                Ok(Some(
                    std::str::from_utf8(&bytes[..end]).map_err(|_| invalid())?,
                ))
            }
            _ => Err(invalid()),
        }
    }

    pub fn fixed(&mut self, expected: u8, len: usize) -> io::Result<()> {
        self.tag(expected)?;
        self.take(len)?;

        Ok(())
    }

    pub fn channels(&mut self) -> io::Result<()> {
        self.tag(TAG_CHANNEL_MAP)?;
        let count = self.byte()?;
        self.take(count.into())?;

        Ok(())
    }

    pub fn volume(&mut self) -> io::Result<Vec<u32>> {
        self.tag(TAG_VOLUME)?;
        let count = self.byte()?;

        if !(1..=MAX_VOLUME_CHANNELS).contains(&count) {
            return Err(invalid());
        }

        (0..count).map(|_| self.raw()).collect()
    }

    pub fn boolean(&mut self) -> io::Result<bool> {
        match self.byte()? {
            TAG_TRUE => Ok(true),
            TAG_FALSE => Ok(false),
            _ => Err(invalid()),
        }
    }

    /// Reads a property list and returns the application properties the panel shows.
    pub fn app_properties(&mut self) -> io::Result<AppProperties> {
        self.tag(TAG_PROPLIST)?;
        let mut properties = AppProperties::default();

        while let Some(key) = self.text()? {
            let size = self.num()?;
            self.tag(TAG_BLOB)?;

            if self.raw()? != size {
                return Err(invalid());
            }

            let data = self.take(size as usize)?;

            let value = data
                .strip_suffix(&[0])
                .and_then(|v| std::str::from_utf8(v).ok())
                .map(String::from);

            match key {
                super::APPLICATION_NAME_KEY => properties.name = value,
                super::APPLICATION_ICON_KEY => properties.icon = value,
                super::APPLICATION_BINARY_KEY => properties.binary = value,
                _ => {}
            }
        }

        Ok(properties)
    }
}

/// Stream property list entries that identify the playing application.
#[derive(Default)]
pub(super) struct AppProperties {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub binary: Option<String>,
}

/// Non-blocking Pulse socket with buffered output and partial-frame input.
pub(super) struct Wire {
    pub socket: UnixStream,
    output: Vec<u8>,
    input: Vec<u8>,
    next: u32,
}

impl Wire {
    pub fn new(socket: UnixStream) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            output: vec![],
            input: vec![],
            next: 0,
        })
    }

    pub fn wants_write(&self) -> bool {
        !self.output.is_empty()
    }

    pub fn send(&mut self, command: u32, args: &[u8]) -> io::Result<u32> {
        let tag = self.next;
        self.next = self.next.wrapping_add(1);
        self.output
            .extend(((COMMAND_PREFIX_LEN + args.len()) as u32).to_be_bytes());
        self.output.extend(FRAME_CHANNEL_CONTROL);
        self.output.extend([0; FRAME_HEADER_PREFIX_LEN]);
        number(&mut self.output, command);
        number(&mut self.output, tag);
        self.output.extend(args);
        self.flush()?;

        Ok(tag)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        while !self.output.is_empty() {
            match self.socket.write(&self.output) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.output.drain(..n);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }

        Ok(())
    }

    /// Reads until the socket would block and returns whole packet payloads.
    pub fn packets(&mut self) -> io::Result<Vec<Vec<u8>>> {
        self.flush()?;
        let mut packets = vec![];
        let mut buf = [0; READ_CHUNK_LEN];

        loop {
            match self.socket.read(&mut buf) {
                Ok(0) if !packets.is_empty() => break,
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => self.input.extend(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }

            let mut used = 0;

            while self.input.len() - used >= FRAME_HEADER_LEN {
                let frame = &self.input[used..];
                let payload_len =
                    u32::from_be_bytes(frame[..4].try_into().expect("four bytes")) as usize;
                let is_control_frame =
                    frame[4..8] == FRAME_CHANNEL_CONTROL && frame[16..20] == FRAME_FLAGS_NONE;

                if payload_len > MAX_PACKET_LEN || !is_control_frame {
                    return Err(invalid());
                }

                let frame_len = FRAME_HEADER_LEN + payload_len;

                if frame.len() < frame_len {
                    break;
                }

                packets.push(frame[FRAME_HEADER_LEN..frame_len].to_vec());
                used += frame_len;
            }

            self.input.drain(..used);
        }

        Ok(packets)
    }
}
