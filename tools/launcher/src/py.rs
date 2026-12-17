//! `os.path` semantics on byte paths, so cached paths compare exactly like the former launcher.

use std::ffi::OsStr;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

pub fn path(bytes: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(bytes))
}

pub fn isabs(value: &[u8]) -> bool {
    value.starts_with(b"/")
}

/// `os.path.join(base, *parts)`.
pub fn join(base: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut out = base.to_vec();
    for part in parts {
        if part.starts_with(b"/") {
            out = part.to_vec();
        } else if out.is_empty() || out.ends_with(b"/") {
            out.extend_from_slice(part);
        } else {
            out.push(b'/');
            out.extend_from_slice(part);
        }
    }
    out
}

pub fn join1(base: &[u8], part: impl AsRef<[u8]>) -> Vec<u8> {
    join(base, &[part.as_ref()])
}

/// `os.path.normpath`.
pub fn normpath(value: &[u8]) -> Vec<u8> {
    if value.is_empty() {
        return b".".to_vec();
    }
    let initial = if value.starts_with(b"//") && !value.starts_with(b"///") {
        2
    } else {
        usize::from(value.starts_with(b"/"))
    };
    let mut parts: Vec<&[u8]> = Vec::new();
    for part in value.split(|byte| *byte == b'/') {
        if part.is_empty() || part == b"." {
            continue;
        }
        if part != b".." || (initial == 0 && parts.is_empty()) || parts.last() == Some(&&b".."[..])
        {
            parts.push(part);
        } else if !parts.is_empty() {
            parts.pop();
        }
    }
    let mut out = vec![b'/'; initial];
    out.extend_from_slice(&parts.join(&b'/'));
    if out.is_empty() { b".".to_vec() } else { out }
}

pub fn cwd() -> io::Result<Vec<u8>> {
    Ok(std::env::current_dir()?
        .into_os_string()
        .into_encoded_bytes())
}

/// `os.path.abspath`.
pub fn abspath(value: &[u8]) -> io::Result<Vec<u8>> {
    if isabs(value) {
        return Ok(normpath(value));
    }
    Ok(normpath(&join1(&cwd()?, value)))
}

fn split_at(value: &[u8]) -> usize {
    value
        .iter()
        .rposition(|byte| *byte == b'/')
        .map_or(0, |index| index + 1)
}

/// `os.path.dirname`.
pub fn dirname(value: &[u8]) -> Vec<u8> {
    let head = &value[..split_at(value)];
    if !head.is_empty() && head.iter().any(|byte| *byte != b'/') {
        let end = head
            .iter()
            .rposition(|byte| *byte != b'/')
            .map_or(0, |index| index + 1);
        return head[..end].to_vec();
    }
    head.to_vec()
}

/// `os.path.basename`.
pub fn basename(value: &[u8]) -> &[u8] {
    &value[split_at(value)..]
}

/// The extension of `os.path.splitext`.
pub fn extension(value: &[u8]) -> &[u8] {
    let name = basename(value);
    let leading = name.iter().take_while(|byte| **byte == b'.').count();
    match name.iter().rposition(|byte| *byte == b'.') {
        Some(dot) if dot >= leading => &name[dot..],
        _ => b"",
    }
}

/// `os.path.relpath(target, start)` split into components.
pub fn relparts(target: &[u8], start: &[u8]) -> io::Result<Vec<Vec<u8>>> {
    let target = abspath(target)?;
    let start = abspath(start)?;
    let split = |value: &[u8]| -> Vec<Vec<u8>> {
        value
            .split(|byte| *byte == b'/')
            .filter(|part| !part.is_empty())
            .map(<[u8]>::to_vec)
            .collect()
    };
    let (target, start) = (split(&target), split(&start));
    let common = target
        .iter()
        .zip(&start)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = vec![b"..".to_vec(); start.len() - common];
    out.extend(target[common..].iter().cloned());
    if out.is_empty() {
        out.push(b".".to_vec());
    }
    Ok(out)
}

/// `os.path.relpath(target, start)`.
pub fn relpath(target: &[u8], start: &[u8]) -> io::Result<Vec<u8>> {
    Ok(relparts(target, start)?.join(&b'/'))
}

pub fn lexists(value: &[u8]) -> bool {
    std::fs::symlink_metadata(path(value)).is_ok()
}

pub fn exists(value: &[u8]) -> bool {
    std::fs::metadata(path(value)).is_ok()
}

pub fn isfile(value: &[u8]) -> bool {
    std::fs::metadata(path(value)).is_ok_and(|meta| meta.is_file())
}

pub fn isdir(value: &[u8]) -> bool {
    std::fs::metadata(path(value)).is_ok_and(|meta| meta.is_dir())
}

pub fn readlink(value: &[u8]) -> io::Result<Vec<u8>> {
    Ok(std::fs::read_link(path(value))?
        .into_os_string()
        .into_encoded_bytes())
}

/// `os.listdir` names in Python `sorted()` order.
pub fn listdir(value: &[u8]) -> io::Result<Vec<Vec<u8>>> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(path(value))? {
        names.push(entry?.file_name().into_encoded_bytes());
    }
    crate::json::py_sort(&mut names);
    Ok(names)
}

/// Python's `OSError` text: `[Errno N] Message: 'path'`.
pub fn os_error(error: &io::Error, value: &[u8]) -> String {
    let text = error.to_string();
    let message = text.split(" (os error").next().unwrap_or(&text);
    match error.raw_os_error() {
        Some(code) => format!(
            "[Errno {code}] {message}: '{}'",
            String::from_utf8_lossy(value)
        ),
        None => format!("{message}: '{}'", String::from_utf8_lossy(value)),
    }
}

pub use crate::realpath::realpath;

#[cfg(test)]
mod tests;
