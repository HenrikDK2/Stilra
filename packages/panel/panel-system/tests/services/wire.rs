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

pub fn dictionary(signature: &str, items: Vec<(Value, Value)>) -> Value {
    let Type::Array(entry) = Type::parse(signature).unwrap().remove(0) else {
        unreachable!()
    };

    Value::Array(
        *entry,
        items
            .into_iter()
            .map(|(k, v)| Value::Entry(Box::new(k), Box::new(v)))
            .collect(),
    )
}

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

pub fn object(
    object_path: &str,
    interface: &str,
    properties: Vec<(&str, Value)>,
) -> (Value, Value) {
    (
        path(object_path),
        dictionary("a{sa{sv}}", vec![(string(interface), props(properties))]),
    )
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

pub fn added((path, interfaces): (Value, Value)) -> Message {
    Message::signal(
        "/org/freedesktop",
        "org.freedesktop.DBus.ObjectManager",
        "InterfacesAdded",
        vec![path, interfaces],
    )
}

/// An `as` array.
pub fn strings(items: &[&str]) -> Value {
    Value::Array(
        Type::Basic('s'),
        items.iter().map(|item| string(item)).collect(),
    )
}

/// An `ObjectManager.InterfacesRemoved` signal for `object_path`.
pub fn removed(object_path: &str, interfaces: &[&str]) -> Message {
    Message::signal(
        "/org/freedesktop",
        "org.freedesktop.DBus.ObjectManager",
        "InterfacesRemoved",
        vec![path(object_path), strings(interfaces)],
    )
}
