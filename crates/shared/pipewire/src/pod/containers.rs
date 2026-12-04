//! Views of Object, Array and Choice bodies.
//!
//! Built only from validated pods, so iteration never fails; any
//! inconsistency (impossible after validation) ends iteration instead of
//! panicking.

use super::parse::{ARRAY_BODY_SIZE, CHOICE_BODY_SIZE, OBJECT_BODY_SIZE};
use super::parse::{read_u32, skip_padded, split_pod};
use super::value::{ChoiceKind, Type};
use super::view::Pod;
use crate::{Error, Result};

/// An Object pod: `{u32 type, u32 id}` then props.
#[derive(Clone, Copy, Debug)]
pub struct Object<'a> {
    object_type: u32,
    id: u32,
    props: &'a [u8],
}

impl<'a> Object<'a> {
    pub(crate) fn from_body(body: &'a [u8]) -> Result<Self> {
        let object_type = read_u32(body, 0).ok_or(Error::Truncated)?;
        let id = read_u32(body, 4).ok_or(Error::Truncated)?;
        let props = body.get(OBJECT_BODY_SIZE..).ok_or(Error::Truncated)?;

        Ok(Self {
            object_type,
            id,
            props,
        })
    }

    /// Object type (`SPA_TYPE_OBJECT_*`, `SPA_TYPE_COMMAND_*`, ...).
    pub fn object_type(&self) -> u32 {
        self.object_type
    }

    /// Object id (param id, command id, ...).
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Props in wire order.
    pub fn props(&self) -> Props<'a> {
        Props { rest: self.props }
    }

    /// First prop with `key`.
    pub fn find(&self, key: u32) -> Option<Prop<'a>> {
        self.props().find(|prop| prop.key == key)
    }
}

/// One object property (`struct spa_pod_prop`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prop<'a> {
    /// Key; meaning depends on the object type.
    pub key: u32,
    /// `ids::prop_flag` bits.
    pub flags: u32,
    /// Value pod.
    pub value: Pod<'a>,
}

/// Iterator over the props of an [`Object`].
#[derive(Clone, Debug)]
pub struct Props<'a> {
    rest: &'a [u8],
}

impl<'a> Iterator for Props<'a> {
    type Item = Prop<'a>;

    fn next(&mut self) -> Option<Prop<'a>> {
        let rest = std::mem::take(&mut self.rest);
        let key = read_u32(rest, 0)?;
        let flags = read_u32(rest, 4)?;
        let (value, used) = split_pod(rest.get(OBJECT_BODY_SIZE..)?).ok()?;

        self.rest = skip_padded(rest, OBJECT_BODY_SIZE + used);

        Some(Prop { key, flags, value })
    }
}

/// An Array pod: packed fixed-size elements of one type.
#[derive(Clone, Copy, Debug)]
pub struct Array<'a> {
    elements: Elements<'a>,
}

impl<'a> Array<'a> {
    pub(crate) fn from_body(body: &'a [u8]) -> Result<Self> {
        let elements = Elements::from_child(body, 0, ARRAY_BODY_SIZE)?;

        Ok(Self { elements })
    }

    /// Element type.
    pub fn value_type(&self) -> Type {
        self.elements.element_type
    }

    /// Number of elements.
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// True when the array has no elements.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Elements as header-less pods of [`Array::value_type`].
    pub fn values(&self) -> Elements<'a> {
        self.elements
    }
}

/// A Choice pod: kind, flags and packed values of one type.
#[derive(Clone, Copy, Debug)]
pub struct Choice<'a> {
    kind: ChoiceKind,
    flags: u32,
    values: Elements<'a>,
}

impl<'a> Choice<'a> {
    pub(crate) fn from_body(body: &'a [u8]) -> Result<Self> {
        let raw_kind = read_u32(body, 0).ok_or(Error::Truncated)?;
        let kind = ChoiceKind::from_raw(raw_kind).ok_or(Error::Malformed("unknown choice type"))?;
        let flags = read_u32(body, 4).ok_or(Error::Truncated)?;
        let values = Elements::from_child(body, 8, CHOICE_BODY_SIZE)?;

        Ok(Self {
            kind,
            flags,
            values,
        })
    }

    /// Choice kind.
    pub fn kind(&self) -> ChoiceKind {
        self.kind
    }

    /// Choice flags field (unused by SPA so far).
    pub fn flags(&self) -> u32 {
        self.flags
    }

    /// Value type.
    pub fn value_type(&self) -> Type {
        self.values.element_type
    }

    /// Values in wire order (meaning per [`ChoiceKind`]). Extra values
    /// beyond what the kind needs are kept; libspa ignores them.
    pub fn values(&self) -> Elements<'a> {
        self.values
    }
}

/// Iterator over packed Array/Choice elements as header-less pods.
#[derive(Clone, Copy, Debug)]
pub struct Elements<'a> {
    element_type: Type,
    element_size: usize,
    data: &'a [u8],
}

impl<'a> Elements<'a> {
    /// Reads the child header at `child_offset` of `body`; elements start
    /// at `data_offset`.
    fn from_child(body: &'a [u8], child_offset: usize, data_offset: usize) -> Result<Self> {
        let element_size = read_u32(body, child_offset).ok_or(Error::Truncated)? as usize;
        let raw_type = read_u32(body, child_offset + 4).ok_or(Error::Truncated)?;
        let element_type =
            Type::from_raw(raw_type).ok_or(Error::Malformed("unsupported element type"))?;
        let data = body.get(data_offset..).ok_or(Error::Truncated)?;

        Ok(Self {
            element_type,
            element_size,
            data,
        })
    }
}

impl<'a> Iterator for Elements<'a> {
    type Item = Pod<'a>;

    fn next(&mut self) -> Option<Pod<'a>> {
        if self.element_size == 0 {
            return None;
        }

        let (element, rest) = self.data.split_at_checked(self.element_size)?;
        self.data = rest;

        Some(Pod::new(self.element_type, element))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self
            .data
            .len()
            .checked_div(self.element_size)
            .unwrap_or_default();

        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for Elements<'_> {}
