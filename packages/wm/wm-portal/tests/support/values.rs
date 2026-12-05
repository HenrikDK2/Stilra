//! D-Bus value builders and readers shared by the flows.
use std::collections::BTreeMap;
use stilra_dbus::{Message, Type, Value};

pub fn string(text: &str) -> Value {
    Value::String(text.into())
}

pub fn path(text: &str) -> Value {
    Value::Path(text.into())
}

pub fn strings(items: &[&str]) -> Value {
    Value::Array(
        Type::Basic('s'),
        items.iter().map(|item| string(item)).collect(),
    )
}

/// `a{sv}` from key and plain value pairs; values are wrapped in variants.
pub fn options(items: Vec<(&str, Value)>) -> Value {
    Value::dict_sv(
        items
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
    )
}

/// restore_data `("wm", 2, {grant: id})` as an app hands it back.
pub fn restore_data(grant_id: &str) -> Value {
    Value::Struct(vec![
        string("wm"),
        Value::U32(2),
        Value::Variant(Box::new(options(vec![("grant", string(grant_id))]))),
    ])
}

/// `a{sv}` read into owned entries with the variants unwrapped.
pub fn dict(value: &Value) -> BTreeMap<String, Value> {
    let entries = value.as_dict_sv().expect("a{sv}");

    entries
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect()
}

/// `(u response, a{sv} results)` of an impl.portal reply.
pub struct Response {
    pub code: u32,
    pub results: BTreeMap<String, Value>,
}

pub fn response(reply: &Message) -> Response {
    match reply.body.as_slice() {
        [Value::U32(code), results] => Response {
            code: *code,
            results: dict(results),
        },
        body => panic!("not a portal response: {:?} {body:?}", reply.error_name),
    }
}

/// The grant id inside Start's restore_data, checking vendor and version.
pub fn grant_id(results: &BTreeMap<String, Value>) -> String {
    let Some(Value::Struct(fields)) = results.get("restore_data") else {
        panic!("no restore_data in {results:?}");
    };

    let [Value::String(vendor), Value::U32(2), Value::Variant(hints)] = fields.as_slice() else {
        panic!("restore_data shape {fields:?}");
    };

    assert_eq!(vendor, "wm");

    match dict(hints).get("grant") {
        Some(Value::String(id)) => id.clone(),
        other => panic!("grant hint {other:?}"),
    }
}

pub fn is_grant_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
