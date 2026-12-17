//! JSON with Python `json` semantics: strings are OS bytes (surrogateescape), integers exact,
//! object equality ignores order, and `encode` matches `json.dumps(separators=(",", ":"))`.

use std::cmp::Ordering;

#[derive(Debug, Clone)]
pub enum Json {
    Null,
    Bool(bool),
    Int(i128),
    /// Non-integer numbers keep their source text; the launcher only compares them.
    Float(String),
    Str(Vec<u8>),
    Arr(Vec<Json>),
    Obj(Vec<(Vec<u8>, Json)>),
}

impl PartialEq for Json {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Json::Null, Json::Null) => true,
            (Json::Bool(a), Json::Bool(b)) => a == b,
            (Json::Int(a), Json::Int(b)) => a == b,
            (Json::Float(a), Json::Float(b)) => a == b,
            (Json::Str(a), Json::Str(b)) => a == b,
            (Json::Arr(a), Json::Arr(b)) => a == b,
            (Json::Obj(a), Json::Obj(b)) => {
                a.len() == b.len() && a.iter().all(|(key, value)| lookup(b, key) == Some(value))
            }
            _ => false,
        }
    }
}

fn lookup<'a>(fields: &'a [(Vec<u8>, Json)], key: &[u8]) -> Option<&'a Json> {
    fields
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
}

impl Json {
    pub fn str(text: impl AsRef<[u8]>) -> Json {
        Json::Str(text.as_ref().to_vec())
    }

    pub fn strs<T: AsRef<[u8]>>(items: impl IntoIterator<Item = T>) -> Json {
        Json::Arr(items.into_iter().map(Json::str).collect())
    }

    pub fn obj() -> Json {
        Json::Obj(Vec::new())
    }

    /// `value.get(key)` of a dict; `None` for other types, like a guarded Python lookup.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => lookup(fields, key.as_bytes()),
            _ => None,
        }
    }

    pub fn get_bytes(&self, key: &[u8]) -> Option<&Json> {
        match self {
            Json::Obj(fields) => lookup(fields, key),
            _ => None,
        }
    }

    /// Insert or replace, keeping the first position like a Python dict.
    pub fn set(&mut self, key: impl AsRef<[u8]>, value: Json) {
        if let Json::Obj(fields) = self {
            let key = key.as_ref();
            match fields.iter_mut().find(|(name, _)| name == key) {
                Some(slot) => slot.1 = value,
                None => fields.push((key.to_vec(), value)),
            }
        }
    }

    pub fn remove(&mut self, key: &[u8]) {
        if let Json::Obj(fields) = self {
            fields.retain(|(name, _)| name != key);
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Json::Str(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&[(Vec<u8>, Json)]> {
        match self {
            Json::Obj(fields) => Some(fields),
            _ => None,
        }
    }

    pub fn is_obj(&self) -> bool {
        matches!(self, Json::Obj(_))
    }

    /// Python truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Json::Null => false,
            Json::Bool(value) => *value,
            Json::Int(value) => *value != 0,
            Json::Float(text) => !text.parse::<f64>().is_ok_and(|value| value == 0.0),
            Json::Str(text) => !text.is_empty(),
            Json::Arr(items) => !items.is_empty(),
            Json::Obj(fields) => !fields.is_empty(),
        }
    }
}

/// Code points of `bytes` decoded as UTF-8 with Python's surrogateescape error handler.
pub fn code_points(bytes: &[u8]) -> Vec<u32> {
    let mut points = Vec::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        points.extend(chunk.valid().chars().map(u32::from));
        points.extend(chunk.invalid().iter().map(|byte| 0xDC00 + u32::from(*byte)));
    }
    points
}

/// Python `str` ordering of two surrogateescape-decoded byte strings.
pub fn py_cmp(left: &[u8], right: &[u8]) -> Ordering {
    if left.is_ascii() && right.is_ascii() {
        return left.cmp(right);
    }
    code_points(left).cmp(&code_points(right))
}

/// Sort byte strings in Python `sorted()` order.
pub fn py_sort(items: &mut [Vec<u8>]) {
    items.sort_by(|left, right| py_cmp(left, right));
}

/// `json.dumps(value, separators=(",", ":"), sort_keys=sorted)` as ASCII bytes.
pub fn encode(value: &Json, sorted: bool) -> Vec<u8> {
    let mut out = Vec::new();
    write(&mut out, value, sorted);
    out
}

fn write(out: &mut Vec<u8>, value: &Json, sorted: bool) {
    match value {
        Json::Null => out.extend_from_slice(b"null"),
        Json::Bool(true) => out.extend_from_slice(b"true"),
        Json::Bool(false) => out.extend_from_slice(b"false"),
        Json::Int(number) => out.extend_from_slice(number.to_string().as_bytes()),
        Json::Float(text) => out.extend_from_slice(text.as_bytes()),
        Json::Str(text) => write_str(out, text),
        Json::Arr(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write(out, item, sorted);
            }
            out.push(b']');
        }
        Json::Obj(fields) => {
            let mut order: Vec<&(Vec<u8>, Json)> = fields.iter().collect();
            if sorted {
                let mut keyed: Vec<_> = order.iter().map(|f| (code_points(&f.0), *f)).collect();
                keyed.sort_by(|a, b| a.0.cmp(&b.0));
                order = keyed.into_iter().map(|(_, field)| field).collect();
            }
            out.push(b'{');
            for (index, (key, item)) in order.into_iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_str(out, key);
                out.push(b':');
                write(out, item, sorted);
            }
            out.push(b'}');
        }
    }
}

fn write_str(out: &mut Vec<u8>, text: &[u8]) {
    out.push(b'"');
    for point in code_points(text) {
        match point {
            0x22 => out.extend_from_slice(b"\\\""),
            0x5C => out.extend_from_slice(b"\\\\"),
            0x0A => out.extend_from_slice(b"\\n"),
            0x0D => out.extend_from_slice(b"\\r"),
            0x09 => out.extend_from_slice(b"\\t"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0C => out.extend_from_slice(b"\\f"),
            0x20..=0x7E => out.push(u8::try_from(point).unwrap_or(b'?')),
            0x10000.. => {
                let value = point - 0x10000;
                escape(out, 0xD800 + (value >> 10));
                escape(out, 0xDC00 + (value & 0x3FF));
            }
            _ => escape(out, point),
        }
    }
    out.push(b'"');
}

fn escape(out: &mut Vec<u8>, unit: u32) {
    out.extend_from_slice(format!("\\u{unit:04x}").as_bytes());
}

pub use crate::json_parse::parse;

#[cfg(test)]
mod tests;
