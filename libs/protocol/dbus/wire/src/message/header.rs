//! Header field array: optional (code, variant) entries after the fixed header.

use super::{HEADER_ALIGNMENT, Message, signature};
use crate::{
    MAX_HEADER_FIELD_ITEMS, Type, Value,
    decode::Reader,
    encode::{pad, put},
    invalid,
    types::code,
};

use std::io::Result;

/// Header field codes from the D-Bus specification.
mod field {
    pub(super) const PATH: u8 = 1;
    pub(super) const INTERFACE: u8 = 2;
    pub(super) const MEMBER: u8 = 3;
    pub(super) const ERROR_NAME: u8 = 4;
    pub(super) const REPLY_SERIAL: u8 = 5;
    pub(super) const DESTINATION: u8 = 6;
    pub(super) const SENDER: u8 = 7;
    pub(super) const SIGNATURE: u8 = 8;
    pub(super) const UNIX_FDS: u8 = 9;
}

impl Message {
    /// Append each present header field as an 8-aligned (code, variant) struct.
    pub(super) fn put_header_fields(&self, out: &mut Vec<u8>) -> Result<()> {
        let signature_text = signature(&self.body);
        Type::parse(&signature_text)?;

        let fields = [
            (field::PATH, self.path.clone().map(Value::Path)),
            (field::INTERFACE, self.interface.clone().map(Value::String)),
            (field::MEMBER, self.member.clone().map(Value::String)),
            (
                field::ERROR_NAME,
                self.error_name.clone().map(Value::String),
            ),
            (field::REPLY_SERIAL, self.reply_serial.map(Value::U32)),
            (
                field::DESTINATION,
                self.destination.clone().map(Value::String),
            ),
            (field::SENDER, self.sender.clone().map(Value::String)),
            (
                field::UNIX_FDS,
                (!self.fds.is_empty()).then_some(Value::U32(self.fds.len() as u32)),
            ),
            (
                field::SIGNATURE,
                (!signature_text.is_empty()).then_some(Value::Signature(signature_text)),
            ),
        ];

        for (field_code, value) in fields {
            let Some(value) = value else {
                continue;
            };

            pad(out, HEADER_ALIGNMENT);
            out.push(field_code);
            put(out, &Value::Variant(Box::new(value)), 0)?
        }

        Ok(())
    }

    /// Read header fields up to `fields_end` and return the body signature and fd count.
    /// Known fields must appear once with the specified type; unknown codes
    /// are skipped.
    pub(super) fn read_header_fields(
        &mut self,
        reader: &mut Reader,
        fields_end: usize,
    ) -> Result<(String, usize)> {
        let mut seen = [false; 256];
        let mut signature_text = String::new();
        let mut fd_count = 0;

        while reader.pos < fields_end {
            reader.align(HEADER_ALIGNMENT)?;
            let field_code = reader.word(1)? as u8;
            let already_seen = std::mem::replace(&mut seen[usize::from(field_code)], true);

            if field_code == 0 || already_seen {
                return Err(invalid());
            }

            reader.items = MAX_HEADER_FIELD_ITEMS;

            let Value::Variant(value) = reader.value(&Type::Basic(code::VARIANT), 0)? else {
                unreachable!("a variant type decodes to a variant")
            };

            match (field_code, *value) {
                (field::PATH, Value::Path(text)) => self.path = Some(text),
                (field::INTERFACE, Value::String(text)) => self.interface = Some(text),
                (field::MEMBER, Value::String(text)) => self.member = Some(text),
                (field::ERROR_NAME, Value::String(text)) => self.error_name = Some(text),
                (field::REPLY_SERIAL, Value::U32(serial)) => self.reply_serial = Some(serial),
                (field::DESTINATION, Value::String(text)) => self.destination = Some(text),
                (field::SENDER, Value::String(text)) => self.sender = Some(text),
                (field::SIGNATURE, Value::Signature(text)) => signature_text = text,
                (field::UNIX_FDS, Value::U32(count)) => fd_count = count as usize,
                (field::PATH..=field::UNIX_FDS, _) => return Err(invalid()),
                _ => {}
            }
        }

        Ok((signature_text, fd_count))
    }
}
