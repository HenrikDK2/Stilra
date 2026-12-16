//! D-Bus messages: header fields, body, and their wire framing.

use crate::{
    MAX_ARRAY_SIZE, MAX_DECODED_ITEMS, MAX_MESSAGE_SIZE, Type, Value,
    decode::Reader,
    encode::{pad, put},
    invalid,
};

use std::{io::Result, os::fd::OwnedFd, sync::Arc};

mod header;

const LITTLE_ENDIAN: u8 = b'l';
const BIG_ENDIAN: u8 = b'B';
const PROTOCOL_VERSION: u8 = 1;

/// Fixed header: endianness, kind, flags, version, body length, serial,
/// header field array length.
pub(crate) const FIXED_HEADER_SIZE: usize = 16;
const BODY_LENGTH_OFFSET: usize = 4;
const SERIAL_OFFSET: usize = 8;
const FIELDS_LENGTH_OFFSET: usize = 12;

/// Header fields and the body both start on an 8-byte boundary.
const HEADER_ALIGNMENT: usize = 8;

const BUS_NAME: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Call = 1,
    Return = 2,
    Error = 3,
    Signal = 4,
}

impl Kind {
    fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            1 => Some(Self::Call),
            2 => Some(Self::Return),
            3 => Some(Self::Error),
            4 => Some(Self::Signal),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Message {
    pub kind: Kind,
    pub flags: u8,
    pub serial: u32,
    pub path: Option<String>,
    pub interface: Option<String>,
    pub member: Option<String>,
    pub error_name: Option<String>,
    pub reply_serial: Option<u32>,
    pub destination: Option<String>,
    pub sender: Option<String>,
    pub body: Vec<Value>,
    /// Descriptors indexed by `Value::Fd` in the body.
    pub fds: Vec<Arc<OwnedFd>>,
}

/// Byte layout of one framed message, read from its fixed header.
pub(crate) struct Frame {
    /// Offset of the body, after the padded header fields.
    pub body_start: usize,
    /// Length of the whole message including the body.
    pub total_size: usize,
}

impl Message {
    fn new(kind: Kind, body: Vec<Value>) -> Self {
        Self {
            kind,
            flags: 0,
            serial: 0,
            path: None,
            interface: None,
            member: None,
            error_name: None,
            reply_serial: None,
            destination: None,
            sender: None,
            body,
            fds: Vec::new(),
        }
    }

    pub fn call(
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> Self {
        let mut message = Self::signal(path, interface, member, body);
        message.kind = Kind::Call;
        message.destination = Some(destination.into());
        message
    }

    pub fn signal(path: &str, interface: &str, member: &str, body: Vec<Value>) -> Self {
        let mut message = Self::new(Kind::Signal, body);
        message.path = Some(path.into());
        message.interface = Some(interface.into());
        message.member = Some(member.into());

        message
    }

    pub fn reply(&self, body: Vec<Value>) -> Self {
        let mut message = Self::new(Kind::Return, body);
        message.reply_serial = Some(self.serial);
        message.destination = self.sender.clone();

        message
    }

    pub fn error(&self, name: &str, text: &str) -> Self {
        let mut message = self.reply(vec![Value::String(text.into())]);
        message.kind = Kind::Error;
        message.error_name = Some(name.into());

        message
    }

    /// Accept a return or error from the expected owner, or an error from the broker.
    /// With no owner, only broker errors qualify. The caller must match the reply serial.
    pub fn is_reply_from(&self, owner: Option<&str>) -> bool {
        matches!(self.kind, Kind::Return | Kind::Error)
            && self.sender.as_deref().is_some_and(|sender| {
                Some(sender) == owner || self.kind == Kind::Error && sender == BUS_NAME
            })
    }

    /// Call a method on the message bus itself.
    pub fn bus(member: &str, body: Vec<Value>) -> Self {
        Self::call(BUS_NAME, BUS_PATH, BUS_NAME, member, body)
    }

    /// Check required header fields per kind, name syntax, and nonzero serials.
    fn validate(&self) -> Result<()> {
        let has_required_fields = match self.kind {
            Kind::Call => self.path.is_some() && self.member.is_some(),
            Kind::Signal => {
                self.path.is_some() && self.interface.is_some() && self.member.is_some()
            }
            Kind::Return => self.reply_serial.is_some(),
            Kind::Error => self.reply_serial.is_some() && self.error_name.is_some(),
        };

        if !self.has_valid_names()
            || !has_required_fields
            || self.serial == 0
            || self.reply_serial == Some(0)
        {
            return Err(invalid());
        }

        Ok(())
    }

    fn has_valid_names(&self) -> bool {
        use crate::names::{bus, interface, member};

        self.member.as_deref().is_none_or(member)
            && self.interface.as_deref().is_none_or(interface)
            && self.error_name.as_deref().is_none_or(interface)
            && self.sender.as_deref().is_none_or(bus)
            && self.destination.as_deref().is_none_or(bus)
    }

    /// Encode the wire bytes. Send the attached descriptors via SCM_RIGHTS.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.encode_into(&mut out, false)?;
        Ok(out)
    }

    pub(crate) fn encode_into(&self, out: &mut Vec<u8>, sensitive: bool) -> Result<()> {
        self.validate()?;

        out.extend([LITTLE_ENDIAN, self.kind as u8, self.flags, PROTOCOL_VERSION]);
        out.extend([0; 4]);
        out.extend(self.serial.to_le_bytes());
        out.extend([0; 4]);

        self.put_header_fields(out)?;
        let fields_length = out.len() - FIXED_HEADER_SIZE;

        if fields_length > MAX_ARRAY_SIZE {
            return Err(invalid());
        }

        write_u32(out, FIELDS_LENGTH_OFFSET, fields_length);

        pad(out, HEADER_ALIGNMENT);
        let body_start = out.len();
        if sensitive {
            out.try_reserve(self.body.iter().map(crate::sensitive::capacity).sum())
                .map_err(|_| invalid())?;
        }

        for value in &self.body {
            validate_fd_indices(value, self.fds.len())?;
            put(out, value, 0)?
        }

        if out.len() > MAX_MESSAGE_SIZE {
            return Err(invalid());
        }

        let body_size = out.len() - body_start;
        write_u32(out, BODY_LENGTH_OFFSET, body_size);

        Ok(())
    }

    /// Decode exactly one complete message in either byte order.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Self::decode_with_fds(bytes, Vec::new(), false)
    }

    /// Like [Self::decode], returning [Value::Bytes] for body byte arrays.
    pub fn decode_packed(bytes: &[u8]) -> Result<Self> {
        Self::decode_with_fds(bytes, Vec::new(), true)
    }

    pub(crate) fn decode_with_fds(
        bytes: &[u8],
        fds: Vec<OwnedFd>,
        packed_bytes: bool,
    ) -> Result<Self> {
        let layout = frame(bytes)?;

        if layout.total_size != bytes.len() {
            return Err(invalid());
        }

        let kind = Kind::from_byte(bytes[1]).ok_or_else(invalid)?;
        let mut message = Self::new(kind, Vec::new());
        message.flags = bytes[2];

        let mut reader = Reader {
            bytes,
            pos: SERIAL_OFFSET,
            little: bytes[0] == LITTLE_ENDIAN,
            items: MAX_DECODED_ITEMS,
            packed_bytes: false,
        };

        message.serial = reader.word(4)? as u32;
        let fields_end = FIXED_HEADER_SIZE + reader.word(4)? as usize;

        reader.bytes = &bytes[..fields_end];
        let (signature_text, fd_count) = message.read_header_fields(&mut reader, fields_end)?;

        if fd_count != fds.len() {
            return Err(invalid());
        }

        message.fds = fds.into_iter().map(Arc::new).collect();
        reader.bytes = bytes;
        reader.items = MAX_DECODED_ITEMS;
        reader.packed_bytes = packed_bytes;
        reader.align(HEADER_ALIGNMENT)?;
        debug_assert_eq!(reader.pos, layout.body_start);

        for body_type in Type::parse(&signature_text)? {
            let value = reader.value(&body_type, 0)?;
            validate_fd_indices(&value, fd_count)?;
            message.body.push(value)
        }

        if reader.pos != layout.total_size {
            return Err(invalid());
        }

        message.validate()?;

        Ok(message)
    }
}

/// Overwrite a little-endian `u32` placeholder at `offset`.
fn write_u32(out: &mut [u8], offset: usize, value: usize) {
    out[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

/// Concatenated signature of every body value.
pub(crate) fn signature(body: &[Value]) -> String {
    body.iter().map(|value| value.ty().signature()).collect()
}

fn validate_fd_indices(value: &Value, count: usize) -> Result<()> {
    match value {
        Value::Fd(index) if *index as usize >= count => Err(invalid()),
        Value::Array(_, items) | Value::Struct(items) => items
            .iter()
            .try_for_each(|item| validate_fd_indices(item, count)),
        Value::Entry(key, entry_value) => {
            validate_fd_indices(key, count)?;
            validate_fd_indices(entry_value, count)
        }
        Value::Variant(inner) => validate_fd_indices(inner, count),
        _ => Ok(()),
    }
}

/// Validate the fixed header of a possibly incomplete message and compute its
/// layout. Needs at least `FIXED_HEADER_SIZE` bytes.
pub(crate) fn frame(bytes: &[u8]) -> Result<Frame> {
    let has_valid_prefix = bytes.len() >= FIXED_HEADER_SIZE
        && matches!(bytes[0], LITTLE_ENDIAN | BIG_ENDIAN)
        && bytes[3] == PROTOCOL_VERSION;
    if !has_valid_prefix {
        return Err(invalid());
    }

    let mut reader = Reader {
        bytes,
        pos: BODY_LENGTH_OFFSET,
        little: bytes[0] == LITTLE_ENDIAN,
        items: MAX_DECODED_ITEMS,
        packed_bytes: false,
    };

    let body_size = reader.word(4)? as usize;
    reader.pos = FIELDS_LENGTH_OFFSET;
    let fields_length = reader.word(4)? as usize;

    let body_start = (FIXED_HEADER_SIZE + fields_length).next_multiple_of(HEADER_ALIGNMENT);
    let total_size = body_start.checked_add(body_size).ok_or_else(invalid)?;

    if fields_length > MAX_ARRAY_SIZE || total_size > MAX_MESSAGE_SIZE {
        return Err(invalid());
    }

    Ok(Frame {
        body_start,
        total_size,
    })
}
