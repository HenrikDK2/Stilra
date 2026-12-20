//! Local filesystem URI encoding without assuming UTF-8 paths.

use std::{
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

const HEX: &[u8; 16] = b"0123456789ABCDEF";

/// Formats a filesystem path as a file URI, retaining its exact Unix bytes.
pub fn encode(path: &Path) -> String {
    format!("file://{}", encode_path(path))
}

/// Encodes path bytes for URI and freedesktop Trash records.
pub fn encode_path(path: &Path) -> String {
    encode_bytes(path.as_os_str().as_bytes(), b"/")
}

/// Encode one UTF-8 field, retaining only the delimiters allowed at this position.
/// Use an empty delimiter set when encoding a single SMB path component.
pub fn encode_field(value: &str, delimiters: &[u8]) -> String {
    encode_bytes(value.as_bytes(), delimiters)
}

fn encode_bytes(bytes: &[u8], delimiters: &[u8]) -> String {
    let mut escaped = String::with_capacity(bytes.len());
    encode_bytes_into(&mut escaped, bytes, delimiters);

    escaped
}

fn encode_bytes_into(escaped: &mut String, bytes: &[u8], delimiters: &[u8]) {
    for &byte in bytes {
        // perf-ok: small bounded `delimiters`; linear scan beats building an index
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || delimiters.contains(&byte) {
            escaped.push(char::from(byte));
        } else {
            escaped.push('%');
            escaped.push(char::from(HEX[usize::from(byte >> 4)]));
            escaped.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
}

/// Decodes a local file URI, accepting empty authority or localhost.
pub fn decode(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);

    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }

    decode_path(path)
}

/// Decode Unix path bytes, rejecting malformed escapes and NUL. The caller
/// validates path components and whether absolute paths are allowed.
pub fn decode_path(path: &str) -> Option<PathBuf> {
    Some(OsString::from_vec(decode_bytes(path)?).into())
}

/// GLib's filename-to-URI punctuation set, for shared thumbnail cache keys.
pub fn encode_gio(path: &Path) -> String {
    format!(
        "file://{}",
        encode_bytes(path.as_os_str().as_bytes(), b"/!$&'()*+,:=@")
    )
}

/// Decode a UTF-8 field exactly once, rejecting malformed escapes and controls.
/// Separator and credential rules belong to the caller's protocol.
pub fn decode_field(value: &str) -> Option<String> {
    let decoded = String::from_utf8(decode_bytes(value)?).ok()?;
    (!decoded.chars().any(char::is_control)).then_some(decoded)
}

fn decode_bytes(value: &str) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(value.len());
    let mut bytes = value.bytes();

    while let Some(byte) = bytes.next() {
        let byte = if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };

        if byte == 0 {
            return None;
        }

        decoded.push(byte);
    }

    Some(decoded)
}

/// Formats local paths as a `text/uri-list` payload.
pub fn encode_list(paths: &[PathBuf]) -> String {
    let mut list = String::new();

    for path in paths {
        list.push_str("file://");
        encode_bytes_into(&mut list, path.as_os_str().as_bytes(), b"/");
        list.push_str("\r\n");
    }

    list
}

/// Reads local paths from a URI list, skipping comments and unsupported URIs.
pub fn decode_list(bytes: &[u8]) -> Vec<PathBuf> {
    bytes
        .split(|&byte| byte == b'\n')
        .filter_map(|line| std::str::from_utf8(line).ok())
        .filter_map(|line| decode(line.trim_end_matches('\r')))
        .filter(|path| path.file_name().is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_paths_are_bytes_while_remote_fields_are_text() {
        let path = PathBuf::from(OsString::from_vec(b"/tmp/x\xff\n".to_vec()));
        assert_eq!(encode(&path), "file:///tmp/x%FF%0A");
        assert_eq!(decode(&encode(&path)), Some(path));
        assert_eq!(decode("file:///tmp/x%00"), None);
        for field in ["%", "%0", "%+1", "%GG", "%00", "%FF", "%0A"] {
            assert_eq!(decode_field(field), None);
        }
        let name = "Å/100%2F+";
        assert_eq!(encode_field(name, b"+"), "%C3%85%2F100%252F+");
        assert_eq!(
            decode_field(&encode_field(name, b"")).as_deref(),
            Some(name)
        );
    }

    #[test]
    fn list_matches_per_path_encoding() {
        let paths = [
            PathBuf::from("/tmp/a b"),
            PathBuf::from(OsString::from_vec(b"/x/\xff\n~".to_vec())),
        ];
        assert_eq!(
            encode_list(&paths),
            "file:///tmp/a%20b\r\nfile:///x/%FF%0A~\r\n"
        );
        assert_eq!(encode_list(&[]), "");
        assert_eq!(decode_list(encode_list(&paths).as_bytes()), paths);
    }
}
