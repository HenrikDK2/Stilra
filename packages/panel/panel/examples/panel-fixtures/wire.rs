//! Wire-format builders shared by the service tests and the panel fixture example.

#![allow(dead_code, reason = "each includer uses a different subset")]

use stilra_dbus::{Message, Type, Value};

pub fn string(text: &str) -> Value {
    Value::String(text.into())
}

pub fn path(text: &str) -> Value {
    Value::Path(text.into())
}

pub fn props(items: Vec<(&str, Value)>) -> Value {
    Value::dict_sv(items.into_iter().map(|(key, v)| (key.into(), v)))
}

pub use stilra_dbus::testing::dictionary;

/// An `aa{sv}` list of `address` entries, each with a `prefix` when given.
pub fn address_list(items: &[(&str, Option<u32>)]) -> Value {
    let item_type = Type::parse("a{sv}").unwrap().remove(0);
    let entries = items
        .iter()
        .map(|(address, prefix)| {
            let mut fields = vec![("address", string(address))];

            if let Some(prefix) = prefix {
                fields.push(("prefix", Value::U32(*prefix)));
            }

            props(fields)
        })
        .collect();

    Value::Array(item_type, entries)
}

pub fn changed(path: &str, interface: &str, properties: Vec<(&str, Value)>) -> Message {
    Message::signal(
        path,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        vec![
            string(interface),
            props(properties),
            Value::Array(Type::Basic('s'), vec![]),
        ],
    )
}

/// An `as` array.
pub fn strings(items: &[&str]) -> Value {
    Value::Array(
        Type::Basic('s'),
        items.iter().map(|item| string(item)).collect(),
    )
}
