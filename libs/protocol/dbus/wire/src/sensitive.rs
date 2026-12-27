//! Opt-in for connections that carry credentials. Erase allocations before
//! growth, removal or drop, including on an incomplete write or disconnect.
use crate::{Message, Value};
use stilra_sys::secret::erase;

impl Message {
    /// Clear decoded strings and byte arrays before dropping a credential reply.
    pub fn erase_body(&mut self) {
        self.body.iter_mut().for_each(erase_value);
        self.body.clear();
    }
}

fn erase_value(value: &mut Value) {
    match value {
        Value::String(text) | Value::Path(text) | Value::Signature(text) => {
            erase(&mut std::mem::take(text).into_bytes());
        }
        Value::Byte(byte) => erase(std::slice::from_mut(byte)),
        Value::Bytes(bytes) => erase(bytes),
        Value::Array(_, items) | Value::Struct(items) => items.iter_mut().for_each(erase_value),
        Value::Entry(key, inner) => {
            erase_value(key);
            erase_value(inner);
        }
        Value::Variant(inner) => erase_value(inner),
        _ => {}
    }
}

// Reserve before writing the first body value. Each value needs at most
// seven alignment bytes and eight fixed bytes, plus its variable payload.
pub(crate) fn capacity(value: &Value) -> usize {
    16 + match value {
        Value::String(text) | Value::Path(text) | Value::Signature(text) => text.len(),
        Value::Bytes(bytes) => bytes.len(),
        Value::Array(_, items) | Value::Struct(items) => items.iter().map(capacity).sum(),
        Value::Entry(key, inner) => capacity(key) + capacity(inner),
        Value::Variant(inner) => inner.ty().signature().len() + capacity(inner),
        _ => 0,
    }
}
