//! D-Bus type signatures and dynamically typed values.

use crate::{MAX_NAME_LENGTH, invalid};
use std::{collections::BTreeMap, io::Result, iter::Peekable, str::Chars};

/// Single-character type codes from the D-Bus signature grammar.
pub(crate) mod code {
    pub const BYTE: char = 'y';
    pub const BOOL: char = 'b';
    pub const I16: char = 'n';
    pub const U16: char = 'q';
    pub const I32: char = 'i';
    pub const U32: char = 'u';
    pub const I64: char = 'x';
    pub const U64: char = 't';
    pub const DOUBLE: char = 'd';
    pub const STRING: char = 's';
    pub const PATH: char = 'o';
    pub const SIGNATURE: char = 'g';
    pub const FD: char = 'h';
    pub const VARIANT: char = 'v';
    pub const ARRAY: char = 'a';
    pub const STRUCT_OPEN: char = '(';
    pub const STRUCT_CLOSE: char = ')';
    pub const ENTRY_OPEN: char = '{';
    pub const ENTRY_CLOSE: char = '}';

    /// Every code that forms a complete type on its own.
    pub const BASIC: &str = "ybnqiuxtdsoghv";
}

/// Deepest array or struct nesting a signature may use, each counted separately.
const MAX_SIGNATURE_DEPTH: usize = 32;

/// Container nesting reached so far while parsing a signature.
#[derive(Clone, Copy, Default)]
struct Depth {
    arrays: usize,
    structures: usize,
}

impl Depth {
    fn in_array(self) -> Self {
        Self {
            arrays: self.arrays + 1,
            ..self
        }
    }

    fn in_structure(self) -> Self {
        Self {
            structures: self.structures + 1,
            ..self
        }
    }

    fn exceeded(self) -> bool {
        self.arrays > MAX_SIGNATURE_DEPTH || self.structures > MAX_SIGNATURE_DEPTH
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Basic(char),
    Array(Box<Type>),
    Struct(Vec<Type>),
    Entry(Box<Type>, Box<Type>),
}

impl Type {
    /// Parse a signature into its sequence of complete types.
    pub fn parse(signature: &str) -> Result<Vec<Self>> {
        if signature.len() > MAX_NAME_LENGTH {
            return Err(invalid());
        }

        let mut chars = signature.chars().peekable();
        let mut types = Vec::new();

        while chars.peek().is_some() {
            types.push(Self::next(&mut chars, Depth::default(), false)?);
        }

        Ok(types)
    }

    /// Parse one complete type. Dict entries are only valid directly inside an
    /// array, which `entry_allowed` signals.
    fn next(chars: &mut Peekable<Chars<'_>>, depth: Depth, entry_allowed: bool) -> Result<Self> {
        if depth.exceeded() {
            return Err(invalid());
        }

        Ok(match chars.next().ok_or_else(invalid)? {
            basic if code::BASIC.contains(basic) => Self::Basic(basic),
            code::ARRAY => Self::Array(Box::new(Self::next(chars, depth.in_array(), true)?)),
            code::STRUCT_OPEN => Self::parse_struct(chars, depth.in_structure())?,
            code::ENTRY_OPEN if entry_allowed => Self::parse_entry(chars, depth.in_structure())?,
            _ => return Err(invalid()),
        })
    }

    /// Parse struct fields after the opening parenthesis.
    fn parse_struct(chars: &mut Peekable<Chars<'_>>, depth: Depth) -> Result<Self> {
        let mut fields = Vec::new();

        while chars.peek() != Some(&code::STRUCT_CLOSE) {
            fields.push(Self::next(chars, depth, false)?);
        }

        chars.next();

        if fields.is_empty() {
            return Err(invalid());
        }

        Ok(Self::Struct(fields))
    }

    /// Parse a dict entry after the opening brace. The key must be a basic
    /// type other than variant.
    fn parse_entry(chars: &mut Peekable<Chars<'_>>, depth: Depth) -> Result<Self> {
        let key = Self::next(chars, depth, false)?;

        if !matches!(key, Self::Basic(key_code) if key_code != code::VARIANT) {
            return Err(invalid());
        }

        let value = Self::next(chars, depth, false)?;

        if chars.next() != Some(code::ENTRY_CLOSE) {
            return Err(invalid());
        }

        Ok(Self::Entry(Box::new(key), Box::new(value)))
    }

    pub fn signature(&self) -> String {
        match self {
            Self::Basic(type_code) => type_code.to_string(),
            Self::Array(element_type) => format!("a{}", element_type.signature()),
            Self::Struct(fields) => format!(
                "({})",
                fields.iter().map(Self::signature).collect::<String>()
            ),
            Self::Entry(key, value) => format!("{{{}{}}}", key.signature(), value.signature()),
        }
    }

    /// Byte alignment of this type in the wire format.
    pub(crate) fn align(&self) -> usize {
        match self {
            Self::Basic(code::BYTE | code::VARIANT | code::SIGNATURE) => 1,
            Self::Basic(code::I16 | code::U16) => 2,
            Self::Basic(code::I64 | code::U64 | code::DOUBLE)
            | Self::Struct(_)
            | Self::Entry(..) => 8,
            _ => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Byte(u8),
    /// Compact outbound `ay`. Decoding still returns an array of byte values.
    Bytes(Vec<u8>),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    Double(f64),
    String(String),
    Path(String),
    Signature(String),
    Fd(u32),
    Array(Type, Vec<Value>),
    Struct(Vec<Value>),
    Entry(Box<Value>, Box<Value>),
    Variant(Box<Value>),
}

impl Value {
    pub fn ty(&self) -> Type {
        Type::Basic(match self {
            Self::Byte(_) => code::BYTE,
            Self::Bytes(_) => return Type::Array(Box::new(Type::Basic(code::BYTE))),
            Self::Bool(_) => code::BOOL,
            Self::I16(_) => code::I16,
            Self::U16(_) => code::U16,
            Self::I32(_) => code::I32,
            Self::U32(_) => code::U32,
            Self::I64(_) => code::I64,
            Self::U64(_) => code::U64,
            Self::Double(_) => code::DOUBLE,
            Self::String(_) => code::STRING,
            Self::Path(_) => code::PATH,
            Self::Signature(_) => code::SIGNATURE,
            Self::Fd(_) => code::FD,
            Self::Variant(_) => code::VARIANT,
            Self::Array(element_type, _) => return Type::Array(Box::new(element_type.clone())),
            Self::Struct(fields) => return Type::Struct(fields.iter().map(Self::ty).collect()),
            Self::Entry(key, value) => {
                return Type::Entry(Box::new(key.ty()), Box::new(value.ty()));
            }
        })
    }

    /// Build an `a{sv}` dictionary, wrapping each value in a variant.
    pub fn dict_sv(items: impl IntoIterator<Item = (String, Value)>) -> Self {
        let entry_type = Type::Entry(
            Box::new(Type::Basic(code::STRING)),
            Box::new(Type::Basic(code::VARIANT)),
        );

        let entries = items
            .into_iter()
            .map(|(key, value)| {
                Self::Entry(
                    Box::new(Self::String(key)),
                    Box::new(Self::Variant(Box::new(value))),
                )
            })
            .collect();

        Self::Array(entry_type, entries)
    }

    /// View an `a{sv}` dictionary as a map from key to unwrapped variant value.
    pub fn as_dict_sv(&self) -> Result<BTreeMap<&str, &Value>> {
        let Self::Array(element_type, items) = self else {
            return Err(invalid());
        };

        if element_type.signature() != "{sv}" {
            return Err(invalid());
        }

        items.iter().map(string_variant_entry).collect()
    }
}

fn string_variant_entry(item: &Value) -> Result<(&str, &Value)> {
    if let Value::Entry(key, value) = item
        && let (Value::String(key), Value::Variant(value)) = (key.as_ref(), value.as_ref())
    {
        Ok((key.as_str(), value.as_ref()))
    } else {
        Err(invalid())
    }
}

/// Object paths: `/`, or `/`-separated nonempty `[A-Za-z0-9_]` elements.
pub(crate) fn path(text: &str) -> bool {
    if text == "/" {
        return true;
    }

    let Some(elements) = text.strip_prefix('/') else {
        return false;
    };

    elements.split('/').all(|element| {
        !element.is_empty()
            && element
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}
