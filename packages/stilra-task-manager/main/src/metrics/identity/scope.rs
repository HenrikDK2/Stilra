//! Systemd cgroup v2 `app.slice` scope lookup for desktop and Flatpak apps.

use super::probe::{CGROUP_LIMIT, read_bounded_into};
use std::path::Path;

/// Reads `/proc/<pid>/cgroup` (bounded) and extracts the unescaped desktop ID
/// from an `app-wm-` or `app-flatpak-` scope under `app.slice/`.
pub(super) fn read_scope_id(proc_path: &Path, scratch: &mut Vec<u8>) -> Option<String> {
    let truncated = read_bounded_into(&proc_path.join("cgroup"), CGROUP_LIMIT, scratch)?;
    let slice = if truncated {
        let end = scratch.iter().rposition(|&b| b == b'\n')?;
        &scratch[..end]
    } else {
        scratch.as_slice()
    };

    let text = std::str::from_utf8(slice).ok()?;
    parse_cgroup(text)
}

fn parse_cgroup(text: &str) -> Option<String> {
    for line in text.lines() {
        let Some(path) = line.strip_prefix("0::") else {
            continue;
        };

        let mut in_app_slice = false;

        for segment in path.split('/') {
            if segment == "app.slice" {
                in_app_slice = true;
                continue;
            }

            if !in_app_slice {
                continue;
            }

            if let Some(id) = parse_scope_unit(segment) {
                return Some(id);
            }
        }
    }

    None
}

fn parse_scope_unit(unit: &str) -> Option<String> {
    let stem = unit.strip_suffix(".scope")?;
    let rest = stem
        .strip_prefix("app-wm-")
        .or_else(|| stem.strip_prefix("app-flatpak-"))?;
    let (escaped_id, suffix) = rest.rsplit_once('-')?;

    if escaped_id.is_empty() || suffix.is_empty() {
        return None;
    }

    unescape_systemd(escaped_id)
}

fn unescape_systemd(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\\' {
            if i + 3 >= bytes.len() || bytes[i + 1] != b'x' {
                return None;
            }

            let hi = hex_nibble(bytes[i + 2])?;
            let lo = hex_nibble(bytes[i + 3])?;
            let byte = (hi << 4) | lo;

            if byte == 0 {
                return None;
            }

            out.push(byte);
            i += 4;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }

    String::from_utf8(out).ok()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
