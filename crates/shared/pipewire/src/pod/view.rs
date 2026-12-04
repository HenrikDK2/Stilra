//! Zero-copy view of one validated POD and its typed accessors.

use super::containers::{Array, Choice, Object};
use super::fields::Fields;
use super::parse::{read_array, skip_padded, split_pod, validate};
use super::value::{Fraction, Rectangle, Type};
use crate::{Error, Result};

/// A borrowed, validated POD: its type and body bytes (header excluded).
///
/// Only [`Pod::parse`], [`Pod::parse_prefix`] and the container views
/// create pods, and they validate the whole tree up front: sizes against
/// the buffer, fixed sizes per type, NUL-terminated strings, packed
/// element sizes, the depth limit [`super::MAX_DEPTH`] and the size limit
/// [`super::MAX_POD_SIZE`]. Iterators over a validated pod therefore
/// yield plain items. Accessors return [`Error::UnexpectedType`] on a type
/// mismatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pod<'a> {
    pod_type: Type,
    body: &'a [u8],
}

impl<'a> Pod<'a> {
    /// Wraps a body; callers inside the crate guarantee validity.
    pub(crate) fn new(pod_type: Type, body: &'a [u8]) -> Self {
        Self { pod_type, body }
    }

    /// Parses and validates exactly one pod; only its padding may follow.
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        let (pod, rest) = Self::parse_prefix(bytes)?;

        if !rest.is_empty() {
            return Err(Error::Malformed("trailing bytes after pod"));
        }

        Ok(pod)
    }

    /// Parses and validates the first pod of `bytes`; returns it and the
    /// bytes after its padding (for example a message footer).
    pub fn parse_prefix(bytes: &'a [u8]) -> Result<(Self, &'a [u8])> {
        let (pod, used) = split_pod(bytes)?;
        validate(pod, 0)?;

        Ok((pod, skip_padded(bytes, used)))
    }

    /// Type of this pod.
    pub fn pod_type(&self) -> Type {
        self.pod_type
    }

    /// Body bytes, header excluded.
    pub fn body(&self) -> &'a [u8] {
        self.body
    }

    /// True for a None pod (often a NULL param or string).
    pub fn is_none(&self) -> bool {
        self.pod_type == Type::None
    }

    fn fixed<const N: usize>(&self, expected: Type) -> Result<[u8; N]> {
        if self.pod_type != expected {
            return Err(Error::UnexpectedType);
        }

        read_array(self.body, 0).ok_or(Error::Malformed("pod size does not match type"))
    }

    /// Bool value (nonzero Int body).
    pub fn as_bool(&self) -> Result<bool> {
        let raw = i32::from_le_bytes(self.fixed(Type::Bool)?);

        Ok(raw != 0)
    }

    /// Id value.
    pub fn as_id(&self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.fixed(Type::Id)?))
    }

    /// Int value.
    pub fn as_int(&self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.fixed(Type::Int)?))
    }

    /// Long value.
    pub fn as_long(&self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.fixed(Type::Long)?))
    }

    /// Float value.
    pub fn as_float(&self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.fixed(Type::Float)?))
    }

    /// Double value.
    pub fn as_double(&self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.fixed(Type::Double)?))
    }

    /// Fd value: an index into the message's fd array; negative means none.
    pub fn as_fd(&self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.fixed(Type::Fd)?))
    }

    /// Rectangle value.
    pub fn as_rectangle(&self) -> Result<Rectangle> {
        let raw: [u8; 8] = self.fixed(Type::Rectangle)?;
        let (width, height) = split_u32_pair(raw);

        Ok(Rectangle { width, height })
    }

    /// Fraction value.
    pub fn as_fraction(&self) -> Result<Fraction> {
        let raw: [u8; 8] = self.fixed(Type::Fraction)?;
        let (num, denom) = split_u32_pair(raw);

        Ok(Fraction { num, denom })
    }

    /// String text up to the first NUL; must be valid UTF-8.
    pub fn as_string(&self) -> Result<&'a str> {
        if self.pod_type != Type::String {
            return Err(Error::UnexpectedType);
        }

        let end = self
            .body
            .iter()
            .position(|&byte| byte == 0)
            .ok_or(Error::Malformed("string not NUL-terminated"))?;
        let text = self.body.get(..end).ok_or(Error::Truncated)?;

        std::str::from_utf8(text).map_err(|_| Error::Malformed("string not UTF-8"))
    }

    /// Bytes value.
    pub fn as_bytes(&self) -> Result<&'a [u8]> {
        if self.pod_type != Type::Bytes {
            return Err(Error::UnexpectedType);
        }

        Ok(self.body)
    }

    /// Struct fields as a cursor and iterator.
    pub fn as_struct(&self) -> Result<Fields<'a>> {
        if self.pod_type != Type::Struct {
            return Err(Error::UnexpectedType);
        }

        Ok(Fields::new(self.body))
    }

    /// Object type, id and props.
    pub fn as_object(&self) -> Result<Object<'a>> {
        if self.pod_type != Type::Object {
            return Err(Error::UnexpectedType);
        }

        Object::from_body(self.body)
    }

    /// Array element type and elements.
    pub fn as_array(&self) -> Result<Array<'a>> {
        if self.pod_type != Type::Array {
            return Err(Error::UnexpectedType);
        }

        Array::from_body(self.body)
    }

    /// Choice kind, flags and values.
    pub fn as_choice(&self) -> Result<Choice<'a>> {
        if self.pod_type != Type::Choice {
            return Err(Error::UnexpectedType);
        }

        Choice::from_body(self.body)
    }
}

/// Splits 8 bytes into two little-endian `u32` values.
fn split_u32_pair(raw: [u8; 8]) -> (u32, u32) {
    let [a0, a1, a2, a3, b0, b1, b2, b3] = raw;

    (
        u32::from_le_bytes([a0, a1, a2, a3]),
        u32::from_le_bytes([b0, b1, b2, b3]),
    )
}
