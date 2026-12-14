use std::fs;

use files_ops::network::Location;
use stilra_dbus::{Kind, Message, Value};

pub(super) fn trusted(message: &Message, location: &Location) -> bool {
    if message.kind != Kind::Return {
        return false;
    }
    let [credentials] = message.body.as_slice() else {
        return false;
    };
    let (Some(pid), Some(uid)) = (
        integer(credentials, "ProcessID"),
        integer(credentials, "UnixUserID"),
    ) else {
        return false;
    };
    if pid == 0 || stilra_sys::peercred::effective_uid() != uid {
        return false;
    }
    let Ok(executable) = fs::read_link(format!("/proc/{pid}/exe")) else {
        return false;
    };
    let name = if location.is_share() {
        "gvfsd-smb"
    } else {
        "gvfsd-smb-browse"
    };
    let Some(actual) = executable.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if actual != name && actual != format!(".{name}-wrapped") {
        return false;
    }
    stilra_os::permissions::verified_tool(&executable).is_ok()
}

fn integer(value: &Value, name: &str) -> Option<u32> {
    let Value::Array(_, values) = value else {
        return None;
    };
    values.iter().find_map(|value| {
        let Value::Entry(key, inner) = value else {
            return None;
        };
        let (Value::String(key), Value::Variant(inner)) = (&**key, &**inner) else {
            return None;
        };
        match &**inner {
            Value::U32(value) if key == name => Some(*value),
            _ => None,
        }
    })
}
