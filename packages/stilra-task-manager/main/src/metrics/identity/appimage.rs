//! AppImage detection, desktop catalog matching, and display-name cleanup.

use super::{
    Catalog, Identity, command,
    probe::{ENVIRON_LIMIT, read_bounded},
    single_line,
};
use std::{fs, path::Path, sync::Arc};

const ARCH_TAGS: &[&str] = &[
    "x86_64", "amd64", "aarch64", "arm64", "x64", "i386", "i686", "armv7l", "riscv64", "linux",
];

pub(super) fn is_appimage_path(path: &str) -> bool {
    let Some(name) = command::basename(path, false) else {
        return false;
    };

    name.len() > ".appimage".len()
        && name
            .get(name.len() - ".appimage".len()..)
            .is_some_and(|ext| ext.eq_ignore_ascii_case(".appimage"))
}

/// Detects an AppImage path from `/proc/<pid>/environ`, `/proc/<pid>/exe`, or `appimage-run`.
pub(super) fn detect_path(
    proc_path: &Path,
    exe: Option<&Path>,
    cmdline: &[&str],
) -> Option<String> {
    if let Some((bytes, truncated)) = read_bounded(&proc_path.join("environ"), ENVIRON_LIMIT)
        && let Some(path) = parse_appimage_env(&bytes, truncated)
    {
        return Some(path);
    }

    if let Some(path) = exe.and_then(Path::to_str).filter(|s| is_appimage_path(s)) {
        return Some(path.to_owned());
    }

    command::extract_command(cmdline).appimage_path
}

pub(super) fn resolve(catalog: &Catalog, raw_path: &str) -> Option<Arc<Identity>> {
    if let Some(identity) = catalog.lookup_exec_path(raw_path) {
        return Some(identity);
    }

    let filename = command::basename(raw_path, false)?;
    let raw_stem = strip_appimage_ext(filename);

    if raw_stem.is_empty() {
        return None;
    }

    let stripped = strip_arch_and_version(raw_stem);

    for candidate in [raw_stem, stripped] {
        let lower = candidate.to_ascii_lowercase();

        if let Some(identity) = catalog.lookup_name(&lower) {
            return Some(identity);
        }
    }

    let display = clean_display_name(filename);
    let key = canonical_or_raw(raw_path);
    Some(Arc::new(Identity::appimage(
        single_line(&display),
        format!("appimage:{key}"),
    )))
}

pub(super) fn clean_display_name(filename: &str) -> String {
    let raw_stem = strip_appimage_ext(filename);

    if raw_stem.is_empty() {
        return filename.to_owned();
    }

    let stripped = strip_arch_and_version(raw_stem);
    let formatted = format_words(stripped);

    if formatted.is_empty() {
        raw_stem.to_owned()
    } else {
        formatted
    }
}

fn parse_appimage_env(bytes: &[u8], truncated: bool) -> Option<String> {
    let slice = if truncated {
        let end = bytes.iter().rposition(|&b| b == 0)?;
        &bytes[..end]
    } else {
        bytes
    };

    for entry in slice.split(|&b| b == 0) {
        let Some(value) = entry.strip_prefix(b"APPIMAGE=") else {
            continue;
        };

        let path = std::str::from_utf8(value).ok()?;

        if valid_appimage_env_path(path) {
            return Some(path.to_owned());
        }

        return None;
    }

    None
}

fn valid_appimage_env_path(path: &str) -> bool {
    path.starts_with('/')
        && !path.ends_with('/')
        && !path.bytes().any(|b| b < 0x20 || b == 0x7f)
        && command::basename(path, false).is_some()
}

fn canonical_or_raw(raw_path: &str) -> String {
    if raw_path.starts_with('/')
        && let Ok(canon) = fs::canonicalize(raw_path)
        && let Some(text) = canon.to_str()
    {
        return text.to_owned();
    }

    raw_path.to_owned()
}

fn strip_appimage_ext(filename: &str) -> &str {
    const EXT: usize = ".appimage".len();

    if filename.len() >= EXT
        && filename
            .get(filename.len() - EXT..)
            .is_some_and(|ext| ext.eq_ignore_ascii_case(".appimage"))
    {
        &filename[..filename.len() - EXT]
    } else {
        filename
    }
}

fn strip_arch_and_version(stem: &str) -> &str {
    let without_arch = strip_trailing_arch(stem);
    let without_ver = strip_version_suffix(without_arch);
    strip_trailing_arch(without_ver)
}

fn strip_trailing_arch(mut stem: &str) -> &str {
    loop {
        let Some(idx) = stem.rfind(['-', '_', '.', ' ']) else {
            return stem;
        };

        let tail = &stem[idx + 1..];

        if ARCH_TAGS.iter().any(|tag| tail.eq_ignore_ascii_case(tag)) {
            stem = &stem[..idx];
        } else {
            return stem;
        }
    }
}

fn strip_version_suffix(stem: &str) -> &str {
    for (idx, ch) in stem.char_indices() {
        if !matches!(ch, '-' | '_' | ' ') {
            continue;
        }

        let rest = &stem[idx + ch.len_utf8()..];

        if is_version_suffix(rest) {
            return &stem[..idx];
        }
    }

    stem
}

fn is_version_suffix(rest: &str) -> bool {
    let (has_v, after_v) = match rest.strip_prefix(['v', 'V']) {
        Some(tail) => (true, tail),
        None => (false, rest),
    };
    let core_len = after_v
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b'.')
        .count();
    let core = &after_v[..core_len];
    let core_ok = core.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && core.bytes().last().is_some_and(|b| b.is_ascii_digit())
        && (core.contains('.') || has_v);

    if !core_ok {
        return false;
    }

    let tail = &after_v[core_len..];

    if tail.is_empty() {
        return true;
    }

    let Some(extra) = tail.strip_prefix(['-', '+', '_']) else {
        return false;
    };

    !extra.is_empty()
        && extra
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_'))
}

fn format_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len());

    for word in text.split(['-', '_', ' ']) {
        if word.is_empty() {
            continue;
        }

        if !out.is_empty() {
            out.push(' ');
        }

        out.push_str(word);
    }

    out
}
