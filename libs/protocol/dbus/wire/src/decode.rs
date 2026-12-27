//! D-Bus wire decoding of values in either byte order.

use crate::{
    MAX_ARRAY_SIZE, MAX_VALUE_DEPTH, PACKED_BYTES_PER_UNIT, Type, Value, invalid,
    types::{code, path},
};

use std::io::Result;

/// Cursor over a message buffer.
///
/// `pos` is an offset from the start of the message, because alignment is
/// relative to it. `bytes` may be temporarily shortened to bound a nested
/// array or the header fields.
pub(crate) struct Reader<'bytes> {
    pub bytes: &'bytes [u8],
    pub pos: usize,
    /// Message byte order: `true` for little endian (`l`), `false` for big (`B`).
    pub little: bool,
    /// Decode budget still allowed in this message; see `MAX_DECODED_ITEMS`.
    pub items: usize,
    pub packed_bytes: bool,
}

impl Reader<'_> {
    fn take(&mut self, length: usize) -> Result<&[u8]> {
        let end = self.pos.checked_add(length).ok_or_else(invalid)?;
        let data = self.bytes.get(self.pos..end).ok_or_else(invalid)?;
        self.pos = end;

        Ok(data)
    }

    /// Skip to the next multiple of `alignment`. Padding bytes must be zero.
    pub fn align(&mut self, alignment: usize) -> Result<()> {
        let length = self.pos.next_multiple_of(alignment) - self.pos;

        if self.take(length)?.iter().any(|byte| *byte != 0) {
            return Err(invalid());
        }

        Ok(())
    }

    /// Read an unsigned integer of `length` bytes (at most 8) in message byte order.
    pub fn word(&mut self, length: usize) -> Result<u64> {
        let little = self.little;
        let data = self.take(length)?;
        let mut buffer = [0; 8];

        Ok(if little {
            buffer[..length].copy_from_slice(data);
            u64::from_le_bytes(buffer)
        } else {
            buffer[8 - length..].copy_from_slice(data);
            u64::from_be_bytes(buffer)
        })
    }

    /// Read one value of `value_type`. `depth` counts enclosing containers.
    pub fn value(&mut self, value_type: &Type, depth: usize) -> Result<Value> {
        if depth > MAX_VALUE_DEPTH {
            return Err(invalid());
        }

        self.charge(1)?;
        self.align(value_type.align())?;

        let child_depth = depth + 1;

        Ok(match value_type {
            Type::Basic(type_code) => self.basic(*type_code, child_depth)?,
            Type::Array(element_type) => self.array(element_type, child_depth)?,
            Type::Struct(field_types) => Value::Struct(
                field_types
                    .iter()
                    .map(|field_type| self.value(field_type, child_depth))
                    .collect::<Result<_>>()?,
            ),
            Type::Entry(key, value) => Value::Entry(
                Box::new(self.value(key, child_depth)?),
                Box::new(self.value(value, child_depth)?),
            ),
        })
    }

    /// Spend `cost` decode budget units.
    pub fn charge(&mut self, cost: usize) -> Result<()> {
        self.items = self.items.checked_sub(cost).ok_or_else(invalid)?;

        Ok(())
    }

    /// Read a basic type or a variant. `child_depth` applies to variant contents.
    fn basic(&mut self, type_code: char, child_depth: usize) -> Result<Value> {
        Ok(match type_code {
            code::BYTE => Value::Byte(self.word(1)? as u8),
            code::BOOL => Value::Bool(match self.word(4)? {
                0 => false,
                1 => true,
                _ => return Err(invalid()),
            }),
            code::I16 => Value::I16(self.word(2)? as i16),
            code::U16 => Value::U16(self.word(2)? as u16),
            code::I32 => Value::I32(self.word(4)? as i32),
            code::U32 => Value::U32(self.word(4)? as u32),
            code::I64 => Value::I64(self.word(8)? as i64),
            code::U64 => Value::U64(self.word(8)?),
            code::DOUBLE => Value::Double(f64::from_bits(self.word(8)?)),
            code::FD => Value::Fd(self.word(4)? as u32),
            code::STRING | code::PATH | code::SIGNATURE => self.text(type_code)?,
            code::VARIANT => self.variant(child_depth)?,
            _ => return Err(invalid()),
        })
    }

    /// Read a length-prefixed, NUL-terminated string, object path, or signature.
    fn text(&mut self, type_code: char) -> Result<Value> {
        let prefix_size = if type_code == code::SIGNATURE { 1 } else { 4 };
        let length = self.word(prefix_size)? as usize;

        let data = self.take(length)?;

        if data.contains(&0) {
            return Err(invalid());
        }

        let text = std::str::from_utf8(data).map_err(|_| invalid())?.to_owned();

        if self.word(1)? != 0 {
            return Err(invalid());
        }

        match type_code {
            code::PATH if path(&text) => Ok(Value::Path(text)),
            code::STRING => Ok(Value::String(text)),
            code::SIGNATURE => {
                Type::parse(&text)?;
                Ok(Value::Signature(text))
            }
            _ => Err(invalid()),
        }
    }

    /// Read a variant: a signature holding exactly one type, then that value.
    fn variant(&mut self, depth: usize) -> Result<Value> {
        let Value::Signature(text) = self.value(&Type::Basic(code::SIGNATURE), depth)? else {
            unreachable!("a signature type decodes to a signature")
        };

        let contained_types = Type::parse(&text)?;
        let [contained_type] = &contained_types[..] else {
            return Err(invalid());
        };

        Ok(Value::Variant(Box::new(self.value(contained_type, depth)?)))
    }

    /// Read an array, bounding element reads by its declared byte length.
    fn array(&mut self, element_type: &Type, depth: usize) -> Result<Value> {
        let length = self.word(4)? as usize;
        self.align(element_type.align())?;

        let end = self.pos + length;

        if length > MAX_ARRAY_SIZE || end > self.bytes.len() {
            return Err(invalid());
        }

        // Every array value owns a copy of its element type.
        self.charge(element_type.nodes())?;

        if self.packed_bytes && *element_type == Type::Basic(code::BYTE) {
            if length != 0 && depth > MAX_VALUE_DEPTH {
                return Err(invalid());
            }
            self.charge(length.div_ceil(PACKED_BYTES_PER_UNIT))?;
            return Ok(Value::Bytes(self.take(length)?.to_vec()));
        }

        let full = self.bytes;
        self.bytes = &full[..end];

        let mut items = Vec::new();

        while self.pos < end {
            items.push(self.value(element_type, depth)?)
        }

        self.bytes = full;

        Ok(Value::Array(element_type.clone(), items))
    }
}
