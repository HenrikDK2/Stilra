//! POD encoder appending to a caller-owned buffer.

use super::parse::{CHOICE_BODY_SIZE, HEADER_SIZE};
use super::value::{ChoiceKind, Element, Fraction, Id, Rectangle, Type};
use super::view::Pod;
use super::{MAX_DEPTH, MAX_POD_SIZE};
use crate::{Error, Result};

/// Appends PODs to a caller-owned `Vec<u8>`.
///
/// Reuse one buffer across messages: the builder only appends, so the
/// sole allocation is vector growth. Writes never fail on the spot;
/// the first problem (a pod over [`MAX_POD_SIZE`], nesting over
/// [`MAX_DEPTH`], frames closed out of order) is kept and reported by
/// [`Builder::finish`].
///
/// ```text
/// use stilra_pipewire::pod::{Builder, Pod};
///
/// let mut buffer = Vec::new();
/// let mut builder = Builder::new(&mut buffer);
/// let fields = builder.push_struct();
/// builder.int(7);
/// builder.string("hi");
/// builder.pop(fields);
/// builder.finish().unwrap();
///
/// let mut cursor = Pod::parse(&buffer).unwrap().as_struct().unwrap();
/// assert_eq!(cursor.next_int(), Ok(7));
/// assert_eq!(cursor.next_string(), Ok("hi"));
/// ```
#[derive(Debug)]
pub struct Builder<'v> {
    buffer: &'v mut Vec<u8>,
    depth: usize,
    error: Option<Error>,
}

/// An open Struct or Object; close it with [`Builder::pop`].
#[derive(Debug)]
#[must_use = "close the frame with Builder::pop"]
pub struct Frame {
    header_offset: usize,
    depth: usize,
}

impl<'v> Builder<'v> {
    /// Starts appending at the end of `buffer`.
    pub fn new(buffer: &'v mut Vec<u8>) -> Self {
        Self {
            buffer,
            depth: 0,
            error: None,
        }
    }

    /// Reports the first error and checks every frame was closed.
    pub fn finish(self) -> Result<()> {
        if let Some(error) = self.error {
            return Err(error);
        }

        if self.depth != 0 {
            return Err(Error::State("unclosed pod frame"));
        }

        Ok(())
    }

    /// None pod.
    pub fn none(&mut self) {
        self.write_header(0, Type::None);
    }

    /// Bool pod.
    pub fn bool(&mut self, value: bool) {
        self.primitive(Type::Bool, &i32::from(value).to_le_bytes());
    }

    /// Id pod.
    pub fn id(&mut self, value: u32) {
        self.scalar(Id(value));
    }

    /// Int pod.
    pub fn int(&mut self, value: i32) {
        self.scalar(value);
    }

    /// Long pod.
    pub fn long(&mut self, value: i64) {
        self.scalar(value);
    }

    /// Float pod.
    pub fn float(&mut self, value: f32) {
        self.scalar(value);
    }

    /// Double pod.
    pub fn double(&mut self, value: f64) {
        self.scalar(value);
    }

    /// Rectangle pod.
    pub fn rectangle(&mut self, value: Rectangle) {
        self.scalar(value);
    }

    /// Fraction pod.
    pub fn fraction(&mut self, value: Fraction) {
        self.scalar(value);
    }

    /// Fd pod: `index` into the message fd array, or -1 for none.
    pub fn fd(&mut self, index: i64) {
        self.primitive(Type::Fd, &index.to_le_bytes());
    }

    /// String pod, NUL appended. An interior NUL ends the decoded text.
    pub fn string(&mut self, text: &str) {
        let size = text.len() + 1;

        if !self.check_size(size) {
            return;
        }

        self.write_header(size, Type::String);
        self.buffer.extend_from_slice(text.as_bytes());
        self.buffer.push(0);
        self.pad(size);
    }

    /// Bytes pod.
    pub fn bytes(&mut self, data: &[u8]) {
        self.primitive(Type::Bytes, data);
    }

    /// Copies a decoded pod verbatim.
    pub fn pod(&mut self, pod: Pod<'_>) {
        self.primitive(pod.pod_type(), pod.body());
    }

    /// Array pod of `values`.
    pub fn array<T: Element>(&mut self, values: &[T]) {
        let Some(size) = self.packed_size(HEADER_SIZE, values.len(), T::SIZE) else {
            return;
        };

        self.write_header(size, Type::Array);
        self.write_header(T::SIZE, T::TYPE);
        self.write_elements(values);
        self.pad(size);
    }

    /// Choice pod of `kind` with `values` (meaning per [`ChoiceKind`]).
    pub fn choice<T: Element>(&mut self, kind: ChoiceKind, flags: u32, values: &[T]) {
        self.choice_parts(kind, flags, &[], values);
    }

    /// Range choice: default, min, max.
    pub fn choice_range<T: Element>(&mut self, default: T, min: T, max: T) {
        self.choice(ChoiceKind::Range, 0, &[default, min, max]);
    }

    /// Step choice: default, min, max, step.
    pub fn choice_step<T: Element>(&mut self, default: T, min: T, max: T, step: T) {
        self.choice(ChoiceKind::Step, 0, &[default, min, max, step]);
    }

    /// Enum choice: `default`, then `alternatives`. SPA convention lists
    /// the default again as the first alternative.
    pub fn choice_enum<T: Element>(&mut self, default: T, alternatives: &[T]) {
        self.choice_parts(ChoiceKind::Enum, 0, &[default], alternatives);
    }

    /// Flags choice of Int `mask` (for example `SPA_PARAM_BUFFERS_dataType`).
    pub fn choice_flags(&mut self, mask: i32) {
        self.choice(ChoiceKind::Flags, 0, &[mask]);
    }

    /// Opens a Struct; write its fields, then [`Builder::pop`].
    pub fn push_struct(&mut self) -> Frame {
        let frame = self.open_frame();
        self.write_header(0, Type::Struct);

        frame
    }

    /// Opens an Object; write props with [`Builder::prop`], then
    /// [`Builder::pop`].
    pub fn push_object(&mut self, object_type: u32, id: u32) -> Frame {
        let frame = self.open_frame();
        self.write_header(0, Type::Object);
        self.write_u32(object_type);
        self.write_u32(id);

        frame
    }

    /// Starts a prop inside an open Object; write exactly one value pod
    /// next. `flags` are `ids::prop_flag` bits (0 for none).
    pub fn prop(&mut self, key: u32, flags: u32) {
        self.write_u32(key);
        self.write_u32(flags);
    }

    /// Closes the innermost frame and patches its size.
    pub fn pop(&mut self, frame: Frame) {
        if frame.depth != self.depth {
            self.fail(Error::State("pod frames closed out of order"));
            return;
        }

        self.depth -= 1;

        let body_start = frame.header_offset + HEADER_SIZE;
        let size = self.buffer.len().saturating_sub(body_start);

        if !self.check_size(size) {
            return;
        }

        let size_field = self
            .buffer
            .get_mut(frame.header_offset..frame.header_offset + 4);

        if let Some(field) = size_field {
            field.copy_from_slice(&(size as u32).to_le_bytes());
        }

        self.pad(size);
    }

    fn open_frame(&mut self) -> Frame {
        self.depth += 1;

        if self.depth > MAX_DEPTH {
            self.fail(Error::TooDeep);
        }

        Frame {
            header_offset: self.buffer.len(),
            depth: self.depth,
        }
    }

    fn choice_parts<T: Element>(&mut self, kind: ChoiceKind, flags: u32, first: &[T], rest: &[T]) {
        let count = first.len() + rest.len();
        let Some(size) = self.packed_size(CHOICE_BODY_SIZE, count, T::SIZE) else {
            return;
        };

        self.write_header(size, Type::Choice);
        self.write_u32(kind as u32);
        self.write_u32(flags);
        self.write_header(T::SIZE, T::TYPE);
        self.write_elements(first);
        self.write_elements(rest);
        self.pad(size);
    }

    fn write_elements<T: Element>(&mut self, values: &[T]) {
        for value in values {
            value.write_le(self.buffer);
        }
    }

    /// Body size of a packed container, or `None` (error kept) when too big.
    fn packed_size(&mut self, prefix: usize, count: usize, element_size: usize) -> Option<usize> {
        let size = count
            .checked_mul(element_size)
            .and_then(|elements| elements.checked_add(prefix));

        match size {
            Some(size) if self.check_size(size) => Some(size),
            Some(_) => None,
            None => {
                self.fail(Error::TooLarge);
                None
            }
        }
    }

    fn scalar<T: Element>(&mut self, value: T) {
        self.write_header(T::SIZE, T::TYPE);
        value.write_le(self.buffer);
        self.pad(T::SIZE);
    }

    fn primitive(&mut self, pod_type: Type, body: &[u8]) {
        if !self.check_size(body.len()) {
            return;
        }

        self.write_header(body.len(), pod_type);
        self.buffer.extend_from_slice(body);
        self.pad(body.len());
    }

    /// Keeps [`Error::TooLarge`] and returns false when `size` is over the limit.
    fn check_size(&mut self, size: usize) -> bool {
        if size > MAX_POD_SIZE {
            self.fail(Error::TooLarge);
            return false;
        }

        true
    }

    /// Writes a pod header; callers checked `size` against [`MAX_POD_SIZE`].
    fn write_header(&mut self, size: usize, pod_type: Type) {
        self.write_u32(size as u32);
        self.write_u32(pod_type.raw());
    }

    fn write_u32(&mut self, value: u32) {
        self.buffer.extend_from_slice(&value.to_le_bytes());
    }

    fn pad(&mut self, size: usize) {
        let padding = size.next_multiple_of(8) - size;

        self.buffer.resize(self.buffer.len() + padding, 0);
    }

    pub(super) fn fail(&mut self, error: Error) {
        self.error.get_or_insert(error);
    }
}
