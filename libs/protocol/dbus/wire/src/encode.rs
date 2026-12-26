//! Little-endian D-Bus wire encoding of values.

use crate::{MAX_ARRAY_SIZE, MAX_VALUE_DEPTH, Type, Value, invalid, types::path};
use std::io::Result;

/// Size of the `u32` length prefix in front of strings and arrays.
const LENGTH_PREFIX_SIZE: usize = 4;

/// Append zero bytes until `out` is a multiple of `align` long.
pub(crate) fn pad(out: &mut Vec<u8>, align: usize) {
    out.resize(out.len().next_multiple_of(align), 0)
}

/// Append `value` at its natural alignment. `depth` counts enclosing containers.
pub(crate) fn put(out: &mut Vec<u8>, value: &Value, depth: usize) -> Result<()> {
    if depth > MAX_VALUE_DEPTH {
        return Err(invalid());
    }

    pad(out, value.ty().align());

    let child_depth = depth + 1;

    match value {
        Value::Byte(number) => out.push(*number),
        Value::Bytes(bytes) => {
            if bytes.len() > MAX_ARRAY_SIZE || (!bytes.is_empty() && child_depth > MAX_VALUE_DEPTH)
            {
                return Err(invalid());
            }
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        Value::Bool(flag) => out.extend(u32::from(*flag).to_le_bytes()),
        Value::I16(number) => out.extend(number.to_le_bytes()),
        Value::U16(number) => out.extend(number.to_le_bytes()),
        Value::I32(number) => out.extend(number.to_le_bytes()),
        Value::U32(number) | Value::Fd(number) => out.extend(number.to_le_bytes()),
        Value::I64(number) => out.extend(number.to_le_bytes()),
        Value::U64(number) => out.extend(number.to_le_bytes()),
        Value::Double(number) => out.extend(number.to_le_bytes()),
        Value::String(text) | Value::Path(text) | Value::Signature(text) => {
            put_text(out, value, text)?
        }
        Value::Variant(inner) => {
            put(out, &Value::Signature(inner.ty().signature()), child_depth)?;
            put(out, inner, child_depth)?
        }
        Value::Struct(fields) => {
            for field in fields {
                put(out, field, child_depth)?
            }
        }
        Value::Entry(key, entry_value) => {
            put(out, key, child_depth)?;
            put(out, entry_value, child_depth)?
        }
        Value::Array(element_type, items) => put_array(out, element_type, items, child_depth)?,
    }

    Ok(())
}

/// Append a string, object path, or signature with its length prefix and
/// trailing NUL. Signatures use a one-byte length, the others a `u32`.
fn put_text(out: &mut Vec<u8>, value: &Value, text: &str) -> Result<()> {
    let is_path = matches!(value, Value::Path(_));

    if text.contains('\0') || is_path && !path(text) {
        return Err(invalid());
    }

    if matches!(value, Value::Signature(_)) {
        Type::parse(text)?;
        out.push(text.len() as u8)
    } else {
        let length = u32::try_from(text.len()).map_err(|_| invalid())?;
        out.extend(length.to_le_bytes())
    }

    out.extend(text.bytes());
    out.push(0);

    Ok(())
}

/// Append an array: a `u32` byte length, padding to the element alignment,
/// then the elements. The length excludes that padding.
fn put_array(out: &mut Vec<u8>, element_type: &Type, items: &[Value], depth: usize) -> Result<()> {
    let length_offset = out.len();
    out.extend([0; LENGTH_PREFIX_SIZE]);
    pad(out, element_type.align());

    let start = out.len();

    for item in items {
        if item.ty() != *element_type {
            return Err(invalid());
        }

        put(out, item, depth)?
    }

    let size = out.len() - start;

    if size > MAX_ARRAY_SIZE {
        return Err(invalid());
    }

    out[length_offset..length_offset + LENGTH_PREFIX_SIZE]
        .copy_from_slice(&(size as u32).to_le_bytes());

    Ok(())
}
