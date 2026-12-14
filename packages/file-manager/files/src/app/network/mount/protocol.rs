use std::{
    io,
    os::unix::ffi::OsStringExt,
    path::{Component, PathBuf},
};

use files_ops::network::Location;
use stilra_dbus::{Message, Type, Value};

use super::{TRACKER, TRACKER_PATH};

pub(super) fn unavailable() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "Network browsing requires a running GVfs service",
    )
}

pub(super) fn tracker(owner: &str, member: &str, body: Vec<Value>) -> Message {
    Message::call(owner, TRACKER_PATH, TRACKER, member, body)
}

fn bytestring(value: &str) -> Value {
    let mut bytes = value.as_bytes().to_vec();
    bytes.push(0);
    Value::Bytes(bytes)
}

pub(super) fn spec(location: &Location) -> Value {
    let fields = location
        .mount_fields()
        .into_iter()
        .map(|(key, value)| {
            Value::Entry(
                Box::new(Value::String(key.into())),
                Box::new(Value::Variant(Box::new(bytestring(&value)))),
            )
        })
        .collect();
    Value::Struct(vec![
        bytestring("/"),
        Value::Array(
            Type::Entry(Box::new(Type::Basic('s')), Box::new(Type::Basic('v'))),
            fields,
        ),
    ])
}

pub(super) fn bytes(value: &Value) -> Option<Vec<u8>> {
    let bytes = match value {
        Value::Bytes(bytes) => bytes.clone(),
        Value::Array(kind, values) if *kind == Type::Basic('y') => values
            .iter()
            .map(|value| match value {
                Value::Byte(byte) => Some(*byte),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?,
        _ => return None,
    };
    let (&0, body) = bytes.split_last()? else {
        return None;
    };
    (!body.contains(&0)).then(|| body.to_vec())
}

fn field<'a>(fields: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Array(_, values) = fields else {
        return None;
    };
    values.iter().find_map(|value| {
        let Value::Entry(key, inner) = value else {
            return None;
        };
        let (Value::String(key), Value::Variant(inner)) = (&**key, &**inner) else {
            return None;
        };
        (key == name).then_some(&**inner)
    })
}

fn matching(spec: &Value, location: &Location) -> bool {
    let Value::Struct(values) = spec else {
        return false;
    };
    let [_, fields] = values.as_slice() else {
        return false;
    };
    location.mount_fields().iter().all(|(key, expected)| {
        field(fields, key)
            .and_then(bytes)
            .is_some_and(|actual| actual == expected.as_bytes())
    })
}

/// A tracker record is typed data; its FUSE path must be absolute and free of
/// traversal. Do not stat or canonicalize it here: FUSE can perform network I/O.
pub(super) fn mounted(body: &[Value], location: &Location) -> io::Result<Option<PathBuf>> {
    let [Value::Struct(values)] = body else {
        return Err(invalid());
    };
    if values.len() != 12 || !matching(&values[10], location) {
        return Err(invalid());
    }
    if !location.is_share() {
        return Ok(None);
    }
    let path = bytes(&values[9]).ok_or_else(invalid)?;
    if path.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "The share has no local GVfs mount",
        ));
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(path));
    if !path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        || !path.components().any(|part| part.as_os_str() == "gvfs")
    {
        return Err(invalid());
    }
    Ok(Some(path.join(location.relative_path())))
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "GVfs returned an invalid network mount",
    )
}
