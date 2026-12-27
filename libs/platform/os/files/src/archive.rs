//! Archive signatures and conventional compound suffixes.

use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

/// Format distinction needed when selecting an external extractor.
///
/// ```text
/// use stilra_os_files::archive::Format;
/// assert_eq!(Format::sniff(b"Rar!\x1a\x07\0"), Some(Format::Rar));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Rar,
    Other,
}

const SUFFIXES: &[&[u8]] = &[
    b".tar.gz",
    b".tar.xz",
    b".tar.bz2",
    b".tar.zst",
    b".tgz",
    b".txz",
    b".tbz2",
    b".zip",
    b".tar",
    b".7z",
    b".rar",
    b".gz",
    b".xz",
    b".bz2",
    b".zst",
];

impl Format {
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"Rar!\x1a\x07") {
            return Some(Self::Rar);
        }

        [
            b"PK\x03\x04".as_slice(),
            b"PK\x05\x06",
            b"7z\xbc\xaf\x27\x1c",
            b"\x1f\x8b",
            b"\xfd7zXZ\0",
            b"BZh",
            b"\x28\xb5\x2f\xfd",
        ]
        .iter()
        .any(|signature| bytes.starts_with(signature))
        .then_some(Self::Other)
        .or_else(|| (bytes.get(257..262) == Some(b"ustar")).then_some(Self::Other))
    }

    pub fn from_suffix(path: &Path) -> Option<Self> {
        let name = path.file_name()?.as_bytes();
        let suffix = suffix(name)?;

        Some(if suffix == b".rar" {
            Self::Rar
        } else {
            Self::Other
        })
    }
}

/// Name for an extracted folder, preserving native filename bytes.
pub fn stem(path: &Path) -> &OsStr {
    let name = path.file_name().unwrap_or_default().as_bytes();
    let end = suffix(name).map_or(name.len(), |suffix| name.len() - suffix.len());
    let stem = OsStr::from_bytes(&name[..end]);

    if stem.is_empty() || stem == "." || stem == ".." {
        OsStr::new("Archive")
    } else {
        stem
    }
}

fn suffix(name: &[u8]) -> Option<&'static [u8]> {
    SUFFIXES.iter().copied().find(|suffix| {
        name.len() >= suffix.len() && name[name.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
    })
}
