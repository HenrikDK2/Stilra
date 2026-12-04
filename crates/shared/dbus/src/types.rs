use crate::invalid;
use std::io::Result;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Basic(char),
    Array(Box<Type>),
    Struct(Vec<Type>),
    Entry(Box<Type>, Box<Type>),
}

impl Type {
    pub fn parse(signature: &str) -> Result<Vec<Self>> {
        if signature.len() > 255 {
            return Err(invalid());
        }
        let mut chars = signature.chars().peekable();
        let mut types = Vec::new();
        while chars.peek().is_some() {
            types.push(Self::next(&mut chars, 0, 0, false)?)
        }
        Ok(types)
    }

    fn next(
        chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
        arrays: usize,
        structures: usize,
        entry: bool,
    ) -> Result<Self> {
        if arrays > 32 || structures > 32 {
            return Err(invalid());
        }
        Ok(match chars.next().ok_or_else(invalid)? {
            code if "ybnqiuxtdsoghv".contains(code) => Self::Basic(code),
            'a' => Self::Array(Box::new(Self::next(chars, arrays + 1, structures, true)?)),
            '(' => {
                let mut fields = Vec::new();
                while chars.peek() != Some(&')') {
                    fields.push(Self::next(chars, arrays, structures + 1, false)?)
                }
                chars.next();
                if fields.is_empty() {
                    return Err(invalid());
                }
                Self::Struct(fields)
            }
            '{' if entry => {
                let key = Self::next(chars, arrays, structures + 1, false)?;
                if !matches!(key, Self::Basic(code) if code != 'v') {
                    return Err(invalid());
                }
                let value = Self::next(chars, arrays, structures + 1, false)?;
                if chars.next() != Some('}') {
                    return Err(invalid());
                }
                Self::Entry(Box::new(key), Box::new(value))
            }
            _ => return Err(invalid()),
        })
    }

    pub fn signature(&self) -> String {
        match self {
            Self::Basic(code) => code.to_string(),
            Self::Array(element_type) => format!("a{}", element_type.signature()),
            Self::Struct(fields) => format!(
                "({})",
                fields.iter().map(Self::signature).collect::<String>()
            ),
            Self::Entry(key, value) => format!("{{{}{}}}", key.signature(), value.signature()),
        }
    }

    pub(crate) fn align(&self) -> usize {
        match self {
            Self::Basic('y' | 'v' | 'g') => 1,
            Self::Basic('n' | 'q') => 2,
            Self::Basic('x' | 't' | 'd') | Self::Struct(_) | Self::Entry(..) => 8,
            _ => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Byte(u8),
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
            Self::Byte(_) => 'y',
            Self::Bool(_) => 'b',
            Self::I16(_) => 'n',
            Self::U16(_) => 'q',
            Self::I32(_) => 'i',
            Self::U32(_) => 'u',
            Self::I64(_) => 'x',
            Self::U64(_) => 't',
            Self::Double(_) => 'd',
            Self::String(_) => 's',
            Self::Path(_) => 'o',
            Self::Signature(_) => 'g',
            Self::Fd(_) => 'h',
            Self::Variant(_) => 'v',
            Self::Array(element_type, _) => return Type::Array(Box::new(element_type.clone())),
            Self::Struct(value) => return Type::Struct(value.iter().map(Self::ty).collect()),
            Self::Entry(key, value) => {
                return Type::Entry(Box::new(key.ty()), Box::new(value.ty()));
            }
        })
    }

    pub fn dict_sv(items: impl IntoIterator<Item = (String, Value)>) -> Self {
        Self::Array(
            Type::Entry(Box::new(Type::Basic('s')), Box::new(Type::Basic('v'))),
            items
                .into_iter()
                .map(|(key, value)| {
                    Self::Entry(
                        Box::new(Self::String(key)),
                        Box::new(Self::Variant(Box::new(value))),
                    )
                })
                .collect(),
        )
    }

    pub fn as_dict_sv(&self) -> Result<std::collections::BTreeMap<&str, &Value>> {
        let Self::Array(element_type, items) = self else {
            return Err(invalid());
        };
        if element_type.signature() != "{sv}" {
            return Err(invalid());
        }
        items
            .iter()
            .map(|item| {
                if let Self::Entry(key, value) = item
                    && let (Self::String(key), Self::Variant(value)) =
                        (key.as_ref(), value.as_ref())
                {
                    Ok((key.as_str(), value.as_ref()))
                } else {
                    Err(invalid())
                }
            })
            .collect()
    }
}

pub(crate) fn path(text: &str) -> bool {
    text == "/"
        || text.strip_prefix('/').is_some_and(|p| {
            p.split('/').all(|code| {
                !code.is_empty() && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        })
}
