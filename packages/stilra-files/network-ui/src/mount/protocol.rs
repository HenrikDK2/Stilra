use std::{
    io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};

use files_ops::network::Location;
use stilra_dbus::{Message, Type, Value};

use super::{TRACKER, TRACKER_PATH};

pub(super) fn unavailable() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotConnected,
        "GVfs is unavailable. Check that GVfs and its SMB backend are running",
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
    let mut prefix = vec![b'/'];
    prefix.extend_from_slice(location.relative_path().as_os_str().as_bytes());
    prefix.push(0);
    Value::Struct(vec![
        Value::Bytes(prefix),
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

/// GVfs exports a stable-name child below runtime/gvfs or the ~/.gvfs fallback.
/// Keep checks lexical: stat or canonicalize can perform network I/O through FUSE.
pub(super) fn mounted(body: &[Value], location: &Location) -> io::Result<Option<PathBuf>> {
    let runtime = stilra_os_api::xdg::runtime_dir();
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    mounted_in(body, location, runtime.as_deref(), home.as_deref())
}

pub(super) fn mounted_in(
    body: &[Value],
    location: &Location,
    runtime_dir: Option<&std::path::Path>,
    home_dir: Option<&std::path::Path>,
) -> io::Result<Option<PathBuf>> {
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
    let expected_runtime = runtime_dir.map(|dir| dir.join("gvfs"));
    let expected_home = home_dir.map(|dir| dir.join(".gvfs"));
    let valid_parent = path.parent().is_some_and(|parent| {
        expected_runtime.as_deref() == Some(parent) || expected_home.as_deref() == Some(parent)
    });
    if !path.is_absolute()
        || path
            .as_os_str()
            .as_bytes()
            .split(|byte| *byte == b'/')
            .any(|part| matches!(part, b"." | b".."))
        || !valid_parent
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
