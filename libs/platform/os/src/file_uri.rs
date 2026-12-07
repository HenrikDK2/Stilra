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
    let bytes = path.as_os_str().as_bytes();
    let mut escaped = String::with_capacity(bytes.len());

    for &byte in bytes {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            escaped.push(char::from(byte));
        } else {
            escaped.push('%');
            escaped.push(char::from(HEX[usize::from(byte >> 4)]));
            escaped.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }

    escaped
}

/// Decodes a local file URI, accepting empty authority or localhost.
pub fn decode(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);

    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }

    let mut decoded = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();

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

    Some(OsString::from_vec(decoded).into())
}

/// Formats local paths as a `text/uri-list` payload.
pub fn encode_list(paths: &[PathBuf]) -> String {
    let mut list = String::new();

    for path in paths {
        list.push_str(&encode(path));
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
