//! Cursor over Struct fields, the shape of every protocol message.

use super::containers::{Array, Choice, Object};
use super::parse::{skip_padded, split_pod};
use super::value::{Fraction, Rectangle};
use super::view::Pod;
use crate::{Error, Result};

/// Fields of a validated Struct pod, in wire order.
///
/// Iterates as plain [`Pod`]s, or reads typed fields with the `next_*`
/// methods. Those return [`Error::Malformed`] when the struct has no more
/// fields and [`Error::UnexpectedType`] when the field has another type.
#[derive(Clone, Debug)]
pub struct Fields<'a> {
    rest: &'a [u8],
}

impl<'a> Fields<'a> {
    pub(crate) fn new(body: &'a [u8]) -> Self {
        Self { rest: body }
    }

    /// True when no fields remain.
    pub fn is_empty(&self) -> bool {
        self.rest.is_empty()
    }

    /// Next field of any type.
    pub fn next_pod(&mut self) -> Result<Pod<'a>> {
        self.next().ok_or(Error::Malformed("missing struct field"))
    }

    /// Next field as Bool.
    pub fn next_bool(&mut self) -> Result<bool> {
        self.next_pod()?.as_bool()
    }

    /// Next field as Id.
    pub fn next_id(&mut self) -> Result<u32> {
        self.next_pod()?.as_id()
    }

    /// Next field as Int.
    pub fn next_int(&mut self) -> Result<i32> {
        self.next_pod()?.as_int()
    }

    /// Next field as Long.
    pub fn next_long(&mut self) -> Result<i64> {
        self.next_pod()?.as_long()
    }

    /// Next field as Fd (index into the message fd array).
    pub fn next_fd(&mut self) -> Result<i64> {
        self.next_pod()?.as_fd()
    }

    /// Next field as Rectangle.
    pub fn next_rectangle(&mut self) -> Result<Rectangle> {
        self.next_pod()?.as_rectangle()
    }

    /// Next field as Fraction.
    pub fn next_fraction(&mut self) -> Result<Fraction> {
        self.next_pod()?.as_fraction()
    }

    /// Next field as String.
    pub fn next_string(&mut self) -> Result<&'a str> {
        self.next_pod()?.as_string()
    }

    /// Next field as String, or `None` for a None pod (a NULL string).
    pub fn next_opt_string(&mut self) -> Result<Option<&'a str>> {
        let pod = self.next_pod()?;

        if pod.is_none() {
            return Ok(None);
        }

        pod.as_string().map(Some)
    }

    /// Next field as Bytes.
    pub fn next_bytes(&mut self) -> Result<&'a [u8]> {
        self.next_pod()?.as_bytes()
    }

    /// Next field as a nested Struct.
    pub fn next_struct(&mut self) -> Result<Fields<'a>> {
        self.next_pod()?.as_struct()
    }

    /// Next field as Object.
    pub fn next_object(&mut self) -> Result<Object<'a>> {
        self.next_pod()?.as_object()
    }

    /// Next field as Array.
    pub fn next_array(&mut self) -> Result<Array<'a>> {
        self.next_pod()?.as_array()
    }

    /// Next field as Choice.
    pub fn next_choice(&mut self) -> Result<Choice<'a>> {
        self.next_pod()?.as_choice()
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Pod<'a>;

    fn next(&mut self) -> Option<Pod<'a>> {
        let rest = std::mem::take(&mut self.rest);
        let (pod, used) = split_pod(rest).ok()?;

        self.rest = skip_padded(rest, used);

        Some(pod)
    }
}
