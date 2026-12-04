use crate::{
    Type, Value,
    decode::Reader,
    encode::{pad, put},
    invalid,
};

use std::io::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Call = 1,
    Return = 2,
    Error = 3,
    Signal = 4,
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
        }
    }

    pub fn call(dest: &str, path: &str, interface: &str, member: &str, body: Vec<Value>) -> Self {
        let mut message = Self::signal(path, interface, member, body);
        message.kind = Kind::Call;
        message.destination = Some(dest.into());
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

    pub fn bus(member: &str, body: Vec<Value>) -> Self {
        Self::call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            member,
            body,
        )
    }

    fn validate(&self) -> Result<()> {
        let has_required_fields = match self.kind {
            Kind::Call => self.path.is_some() && self.member.is_some(),
            Kind::Signal => {
                self.path.is_some() && self.interface.is_some() && self.member.is_some()
            }
            Kind::Return => self.reply_serial.is_some(),
            Kind::Error => self.reply_serial.is_some() && self.error_name.is_some(),
        };
        let valid_names = self.member.as_deref().is_none_or(crate::names::member)
            && self
                .interface
                .as_deref()
                .is_none_or(crate::names::interface)
            && self
                .error_name
                .as_deref()
                .is_none_or(crate::names::interface)
            && self.sender.as_deref().is_none_or(crate::names::bus)
            && self.destination.as_deref().is_none_or(crate::names::bus);

        if !valid_names || !has_required_fields || self.serial == 0 || self.reply_serial == Some(0)
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut out = vec![b'l', self.kind as u8, self.flags, 1];
        out.extend([0; 4]);
        out.extend(self.serial.to_le_bytes());
        out.extend([0; 4]);
        let signature_text = signature(&self.body);
        Type::parse(&signature_text)?;
        let fields = [
            self.path.clone().map(Value::Path),
            self.interface.clone().map(Value::String),
            self.member.clone().map(Value::String),
            self.error_name.clone().map(Value::String),
            self.reply_serial.map(Value::U32),
            self.destination.clone().map(Value::String),
            self.sender.clone().map(Value::String),
            (!signature_text.is_empty()).then_some(Value::Signature(signature_text)),
        ];
        for (i, value) in fields.into_iter().enumerate() {
            if let Some(value) = value {
                pad(&mut out, 8);
                out.push(i as u8 + 1);
                put(&mut out, &Value::Variant(Box::new(value)), 0)?
            }
        }
        let header = out.len() - 16;
        if header > 1 << 26 {
            return Err(invalid());
        }
        out[12..16].copy_from_slice(&(header as u32).to_le_bytes());
        pad(&mut out, 8);
        let start = out.len();
        for value in &self.body {
            reject_file_descriptors(value)?;
            put(&mut out, value, 0)?
        }
        if out.len() > 1 << 27 {
            return Err(invalid());
        }
        let size = out.len() - start;
        out[4..8].copy_from_slice(&(size as u32).to_le_bytes());
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let (start, total) = frame(bytes)?;
        if total != bytes.len() {
            return Err(invalid());
        }
        let mut reader = Reader {
            bytes,
            pos: 8,
            little: bytes[0] == b'l',
        };
        let kind = match bytes[1] {
            1 => Kind::Call,
            2 => Kind::Return,
            3 => Kind::Error,
            4 => Kind::Signal,
            _ => return Err(invalid()),
        };
        let mut message = Self::new(kind, Vec::new());
        message.flags = bytes[2];
        message.serial = reader.word(4)? as u32;
        let end = 16 + reader.word(4)? as usize;
        reader.bytes = &bytes[..end];
        let mut seen = [false; 256];
        let mut signature_text = String::new();
        while reader.pos < end {
            reader.align(8)?;
            let id = reader.word(1)? as usize;
            if id == 0 || std::mem::replace(&mut seen[id], true) {
                return Err(invalid());
            }
            let Value::Variant(value) = reader.value(&Type::Basic('v'), 0)? else {
                unreachable!()
            };
            match (id, *value) {
                (1, Value::Path(s)) => message.path = Some(s),
                (2, Value::String(s)) => message.interface = Some(s),
                (3, Value::String(s)) => message.member = Some(s),
                (4, Value::String(s)) => message.error_name = Some(s),
                (5, Value::U32(n)) => message.reply_serial = Some(n),
                (6, Value::String(s)) => message.destination = Some(s),
                (7, Value::String(s)) => message.sender = Some(s),
                (8, Value::Signature(s)) => signature_text = s,
                (9, Value::U32(0)) => {}
                (1..=9, _) => return Err(invalid()),
                _ => {}
            }
        }
        reader.bytes = bytes;
        reader.align(8)?;
        debug_assert_eq!(reader.pos, start);
        for t in Type::parse(&signature_text)? {
            let value = reader.value(&t, 0)?;
            reject_file_descriptors(&value)?;
            message.body.push(value)
        }
        if reader.pos != total {
            return Err(invalid());
        }
        message.validate()?;
        Ok(message)
    }
}

pub(crate) fn signature(body: &[Value]) -> String {
    body.iter().map(|value| value.ty().signature()).collect()
}

fn reject_file_descriptors(value: &Value) -> Result<()> {
    match value {
        Value::Fd(_) => Err(std::io::Error::other("SCM_RIGHTS unavailable")),
        Value::Array(_, vs) | Value::Struct(vs) => vs.iter().try_for_each(reject_file_descriptors),
        Value::Entry(k, value) => {
            reject_file_descriptors(k)?;
            reject_file_descriptors(value)
        }
        Value::Variant(value) => reject_file_descriptors(value),
        _ => Ok(()),
    }
}

pub(crate) fn frame(bytes: &[u8]) -> Result<(usize, usize)> {
    if bytes.len() < 16 || !matches!(bytes[0], b'l' | b'B') || bytes[3] != 1 {
        return Err(invalid());
    }
    let mut reader = Reader {
        bytes,
        pos: 4,
        little: bytes[0] == b'l',
    };
    let body = reader.word(4)? as usize;
    reader.pos = 12;
    let header = reader.word(4)? as usize;
    let start = (16 + header).next_multiple_of(8);
    let total = start.checked_add(body).ok_or_else(invalid)?;
    if header > 1 << 26 || total > 1 << 27 {
        return Err(invalid());
    }
    Ok((start, total))
}
