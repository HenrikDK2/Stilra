//! Builders and readers for D-Bus values the fakes exchange.

use stilra_dbus::testing::dictionary;
use stilra_dbus::{Type, Value};

pub fn string(text: &str) -> Value {
    Value::String(text.into())
}

pub fn path(text: &str) -> Value {
    Value::Path(text.into())
}

pub fn variant(value: Value) -> Value {
    Value::Variant(Box::new(value))
}

/// `ay` from raw bytes.
pub fn bytes(data: &[u8]) -> Value {
    Value::Array(
        Type::Basic('y'),
        data.iter().copied().map(Value::Byte).collect(),
    )
}

/// NUL-terminated byte string, the form UDisks uses for paths.
pub fn byte_string(text: &str) -> Value {
    let mut data = text.as_bytes().to_vec();
    data.push(0);

    bytes(&data)
}

/// `as`.
pub fn strings<'a>(items: impl IntoIterator<Item = &'a str>) -> Value {
    Value::Array(Type::Basic('s'), items.into_iter().map(string).collect())
}

/// `ao`.
pub fn paths<'a>(items: impl IntoIterator<Item = &'a str>) -> Value {
    Value::Array(Type::Basic('o'), items.into_iter().map(path).collect())
}

/// `a{ss}`.
pub fn string_map<'a>(items: impl IntoIterator<Item = (&'a str, &'a str)>) -> Value {
    dictionary(
        "a{ss}",
        items
            .into_iter()
            .map(|(key, value)| (string(key), string(value))),
    )
}

/// `a{sv}` with the given values.
pub fn properties<'a>(items: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    Value::dict_sv(items.into_iter().map(|(key, value)| (key.into(), value)))
}

/// `a{sa{sv}}`: one section name to its settings, the NetworkManager settings shape.
pub fn sections<'a>(items: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    dictionary(
        "a{sa{sv}}",
        items.into_iter().map(|(key, value)| (string(key), value)),
    )
}

/// Copy of `value` with every dictionary's entries sorted by key, so two values that differ
/// only in dictionary order compare equal.
pub fn canonical(value: &Value) -> Value {
    match value {
        Value::Array(element, items) => {
            let mut items: Vec<Value> = items.iter().map(canonical).collect();
            items.sort_by_key(|item| match item {
                Value::Entry(key, _) => format!("{key:?}"),
                _ => String::new(),
            });
            Value::Array(element.clone(), items)
        }
        Value::Struct(items) => Value::Struct(items.iter().map(canonical).collect()),
        Value::Entry(key, value) => Value::Entry(key.clone(), Box::new(canonical(value))),
        Value::Variant(inner) => Value::Variant(Box::new(canonical(inner))),
        other => other.clone(),
    }
}

/// Whether two bodies are equal up to dictionary order.
pub fn same(left: &[Value], right: &[Value]) -> bool {
    left.iter().map(canonical).eq(right.iter().map(canonical))
}

/// The text of a string-like value.
pub fn text(value: &Value) -> &str {
    match value {
        Value::String(text) | Value::Path(text) => text,
        Value::Variant(inner) => text(inner),
        other => panic!("expected a string, got {other:?}"),
    }
}

/// Entries of an `a{ss}` or `a{sv}` map by key, values unwrapped from variants.
pub fn lookup<'a>(map: &'a Value, key: &str) -> Option<&'a Value> {
    let Value::Array(_, entries) = map else {
        return None;
    };

    entries.iter().find_map(|entry| match entry {
        Value::Entry(name, value) if text(name) == key => Some(match value.as_ref() {
            Value::Variant(inner) => inner.as_ref(),
            other => other,
        }),
        _ => None,
    })
}
