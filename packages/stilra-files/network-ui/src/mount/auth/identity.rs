use std::fs;

use files_ops::network::Location;
use stilra_dbus::{Kind, Message, Value};

pub(super) fn verify(message: &Message, location: &Location) -> Result<(), &'static str> {
    if message.kind != Kind::Return {
        return Err("credentials_unavailable");
    }
    let [credentials] = message.body.as_slice() else {
        return Err("credentials_invalid");
    };
    let (Some(pid), Some(uid)) = (
        integer(credentials, "ProcessID"),
        integer(credentials, "UnixUserID"),
    ) else {
        return Err("credentials_incomplete");
    };
    if pid == 0 {
        return Err("process_invalid");
    }
    if stilra_sys::peercred::effective_uid() != uid {
        return Err("user_mismatch");
    }
    let executable =
        fs::read_link(format!("/proc/{pid}/exe")).map_err(|_| "executable_unavailable")?;
    let name = if location.is_share() {
        "gvfsd-smb"
    } else {
        "gvfsd-smb-browse"
    };
    let Some(actual) = executable.file_name().and_then(|name| name.to_str()) else {
        return Err("executable_invalid");
    };
    if !backend_matches(actual, name) {
        return Err("backend_mismatch");
    }

    stilra_os_files::permissions::verified_tool(&executable)
        .map(|_| ())
        .map_err(|_| "executable_untrusted")
}

fn backend_matches(actual: &str, expected: &str) -> bool {
    actual == expected || actual == format!(".{expected}-wrapped")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_expected_backend_and_standard_nix_wrapper_match() {
        for expected in ["gvfsd-smb", "gvfsd-smb-browse"] {
            assert!(backend_matches(expected, expected));
            assert!(backend_matches(&format!(".{expected}-wrapped"), expected));
            assert!(!backend_matches(&format!("{expected}-helper"), expected));
        }
        assert!(!backend_matches("gvfsd-smb-browse", "gvfsd-smb"));
        assert!(!backend_matches(".gvfsd-smb-wrapped", "gvfsd-smb-browse"));
    }
}
