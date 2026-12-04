use crate::{Type, Value, invalid, types::path};
use std::io::Result;
pub(crate) struct Reader<'alignment> {
    pub bytes: &'alignment [u8],
    pub pos: usize,
    pub little: bool,
}

impl Reader<'_> {
    fn take(&mut self, length: usize) -> Result<&[u8]> {
        let end = self.pos.checked_add(length).ok_or_else(invalid)?;
        let data = self.bytes.get(self.pos..end).ok_or_else(invalid)?;
        self.pos = end;
        Ok(data)
    }

    pub fn align(&mut self, alignment: usize) -> Result<()> {
        let length = self.pos.next_multiple_of(alignment) - self.pos;
        if self.take(length)?.iter().any(|b| *b != 0) {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn word(&mut self, length: usize) -> Result<u64> {
        let little = self.little;
        let data = self.take(length)?;
        let mut buf = [0; 8];
        Ok(if little {
            buf[..length].copy_from_slice(data);
            u64::from_le_bytes(buf)
        } else {
            buf[8 - length..].copy_from_slice(data);
            u64::from_be_bytes(buf)
        })
    }

    pub fn value(&mut self, value_type: &Type, depth: usize) -> Result<Value> {
        if depth > 64 {
            return Err(invalid());
        }
        self.align(value_type.align())?;
        Ok(match value_type {
            Type::Basic(code) => match code {
                'y' => Value::Byte(self.word(1)? as u8),
                'b' => Value::Bool(match self.word(4)? {
                    0 => false,
                    1 => true,
                    _ => return Err(invalid()),
                }),
                'n' => Value::I16(self.word(2)? as i16),
                'q' => Value::U16(self.word(2)? as u16),
                'i' => Value::I32(self.word(4)? as i32),
                'u' => Value::U32(self.word(4)? as u32),
                'x' => Value::I64(self.word(8)? as i64),
                't' => Value::U64(self.word(8)?),
                'd' => Value::Double(f64::from_bits(self.word(8)?)),
                'h' => Value::Fd(self.word(4)? as u32),
                's' | 'o' | 'g' => {
                    let length = self.word(if *code == 'g' { 1 } else { 4 })? as usize;
                    let data = self.take(length)?;
                    if data.contains(&0) {
                        return Err(invalid());
                    }
                    let text = std::str::from_utf8(data).map_err(|_| invalid())?.to_owned();
                    if self.word(1)? != 0 {
                        return Err(invalid());
                    }
                    match code {
                        'o' if path(&text) => Value::Path(text),
                        's' => Value::String(text),
                        'g' => {
                            Type::parse(&text)?;
                            Value::Signature(text)
                        }
                        _ => return Err(invalid()),
                    }
                }
                'v' => {
                    let Value::Signature(text) = self.value(&Type::Basic('g'), depth + 1)? else {
                        unreachable!()
                    };
                    let field_types = Type::parse(&text)?;
                    let [ty] = &field_types[..] else {
                        return Err(invalid());
                    };
                    Value::Variant(Box::new(self.value(ty, depth + 1)?))
                }
                _ => return Err(invalid()),
            },
            Type::Array(value_type) => {
                let length = self.word(4)? as usize;
                self.align(value_type.align())?;
                let end = self.pos + length;
                if length > 1 << 26 || end > self.bytes.len() {
                    return Err(invalid());
                }
                let full = self.bytes;
                self.bytes = &full[..end];
                let mut items = Vec::new();
                while self.pos < end {
                    items.push(self.value(value_type, depth + 1)?)
                }
                self.bytes = full;
                Value::Array((**value_type).clone(), items)
            }
            Type::Struct(field_types) => Value::Struct(
                field_types
                    .iter()
                    .map(|value_type| self.value(value_type, depth + 1))
                    .collect::<Result<_>>()?,
            ),
            Type::Entry(key, value) => Value::Entry(
                Box::new(self.value(key, depth + 1)?),
                Box::new(self.value(value, depth + 1)?),
            ),
        })
    }
}
