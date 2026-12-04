use crate::{Type, Value, invalid, types::path};
use std::io::Result;
pub(crate) fn pad(out: &mut Vec<u8>, align: usize) {
    out.resize(out.len().next_multiple_of(align), 0)
}

pub(crate) fn put(out: &mut Vec<u8>, value: &Value, depth: usize) -> Result<()> {
    if depth > 64 {
        return Err(invalid());
    }
    pad(out, value.ty().align());
    match value {
        Value::Byte(number) => out.push(*number),
        Value::Bool(b) => out.extend(u32::from(*b).to_le_bytes()),
        Value::I16(number) => out.extend(number.to_le_bytes()),
        Value::U16(number) => out.extend(number.to_le_bytes()),
        Value::I32(number) => out.extend(number.to_le_bytes()),
        Value::U32(number) | Value::Fd(number) => out.extend(number.to_le_bytes()),
        Value::I64(number) => out.extend(number.to_le_bytes()),
        Value::U64(number) => out.extend(number.to_le_bytes()),
        Value::Double(number) => out.extend(number.to_le_bytes()),
        Value::String(text) | Value::Path(text) | Value::Signature(text) => {
            if text.contains('\0') || matches!(value, Value::Path(_)) && !path(text) {
                return Err(invalid());
            }
            if matches!(value, Value::Signature(_)) {
                Type::parse(text)?;
                out.push(text.len() as u8)
            } else {
                out.extend(
                    u32::try_from(text.len())
                        .map_err(|_| invalid())?
                        .to_le_bytes(),
                )
            }
            out.extend(text.bytes());
            out.push(0)
        }
        Value::Variant(value) => {
            put(out, &Value::Signature(value.ty().signature()), depth + 1)?;
            put(out, value, depth + 1)?
        }
        Value::Struct(value) => {
            for item in value {
                put(out, item, depth + 1)?
            }
        }
        Value::Entry(key, value) => {
            put(out, key, depth + 1)?;
            put(out, value, depth + 1)?
        }
        Value::Array(element_type, items) => {
            let length_offset = out.len();
            out.extend([0; 4]);
            pad(out, element_type.align());
            let start = out.len();
            for item in items {
                if item.ty() != *element_type {
                    return Err(invalid());
                }
                put(out, item, depth + 1)?
            }
            let size = out.len() - start;
            if size > 1 << 26 {
                return Err(invalid());
            }
            out[length_offset..length_offset + 4].copy_from_slice(&(size as u32).to_le_bytes())
        }
    }
    Ok(())
}
