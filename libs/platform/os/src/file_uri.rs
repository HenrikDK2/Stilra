//! Local filesystem URI encoding without assuming UTF-8 paths.

use std::{
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

const HEX: &[u8; 16] = b"0123456789ABCDEF";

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
