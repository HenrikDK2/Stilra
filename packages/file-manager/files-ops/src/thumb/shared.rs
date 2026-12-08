//! Read-only lookup in the freedesktop shared thumbnail cache.
//!
//! Entries are trusted only when their `Thumb::URI` and `Thumb::MTime` text chunks match
//! the file. This module never writes there.

use std::{fs::File, io::Read, path::Path};

use stilra_image::thumbnail::Tile;
use stilra_os::xdg;

const MAX_ENTRY: u64 = 8 * 1024 * 1024;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Largest first, so a tile is never upscaled from a smaller rendition.
const SIZES: [&str; 3] = ["x-large", "large", "normal"];

pub(super) fn lookup(path: &Path, mtime: i64, size: (usize, usize), pixels: usize) -> Option<Tile> {
    let root = xdg::cache_home()?.join("thumbnails");
    lookup_in(&root, path, mtime, size, pixels)
}

fn lookup_in(
    root: &Path,
    path: &Path,
    mtime: i64,
    size: (usize, usize),
    pixels: usize,
) -> Option<Tile> {
    let uri = uri(path)?;
    let name = format!("{}.png", super::md5::hex(uri.as_bytes()));

    SIZES.iter().find_map(|directory| {
        let file = File::open(root.join(directory).join(&name)).ok()?;

        if !file.metadata().ok()?.is_file() {
            return None;
        }

        let mut bytes = Vec::new();
        file.take(MAX_ENTRY + 1).read_to_end(&mut bytes).ok()?;

        (bytes.len() as u64 <= MAX_ENTRY && matches(&bytes, &uri, mtime))
            .then(|| Tile::decode(&bytes, size, pixels).ok())?
    })
}

/// `file://` URI with RFC 3986 percent-encoding of everything but unreserved bytes and `/`.
pub(super) fn uri(path: &Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;

    if !path.is_absolute() {
        return None;
    }

    let mut uri = String::from("file://");

    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }

    Some(uri)
}

fn matches(png: &[u8], uri: &str, mtime: i64) -> bool {
    let Some(mut rest) = png.strip_prefix(PNG_SIGNATURE) else {
        return false;
    };

    let (mut found_uri, mut found_mtime) = (false, false);

    while let Some((header, tail)) = rest.split_at_checked(8) {
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let kind = &header[4..];

        let Some((data, tail)) = tail.split_at_checked(length) else {
            return false;
        };

        rest = tail.get(4..).unwrap_or_default();

        match kind {
            b"IDAT" | b"IEND" => break,
            b"tEXt" => {
                let Some(split) = data.iter().position(|&byte| byte == 0) else {
                    continue;
                };

                let text = &data[split + 1..];

                match &data[..split] {
                    b"Thumb::URI" => found_uri = text == uri.as_bytes(),
                    b"Thumb::MTime" => {
                        found_mtime = std::str::from_utf8(text)
                            .ok()
                            .and_then(|text| text.trim().parse::<i64>().ok())
                            == Some(mtime);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    found_uri && found_mtime
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn png(uri: &str, mtime: &str, extra_first: bool) -> Vec<u8> {
        let chunk = |kind: &[u8], data: &[u8]| {
            let mut out = (data.len() as u32).to_be_bytes().to_vec();
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            out.extend_from_slice(&[0; 4]);
            out
        };

        let mut bytes = PNG_SIGNATURE.to_vec();

        if extra_first {
            bytes.extend(chunk(b"tEXt", b"Software\0test"));
        }

        bytes.extend(chunk(b"tEXt", format!("Thumb::URI\0{uri}").as_bytes()));
        bytes.extend(chunk(b"tEXt", format!("Thumb::MTime\0{mtime}").as_bytes()));
        bytes.extend(chunk(b"IDAT", b""));

        bytes
    }

    #[test]
    fn encodes_uri_like_gio() {
        assert_eq!(
            uri(Path::new("/a b/é.mkv")).unwrap(),
            "file:///a%20b/%C3%A9.mkv"
        );
        assert_eq!(uri(Path::new("rel")), None);
    }

    #[test]
    fn requires_matching_uri_and_mtime() {
        let uri = "file:///v/a.mkv";
        assert!(matches(&png(uri, "42", true), uri, 42));
        assert!(!matches(&png(uri, "42", false), uri, 43));
        assert!(!matches(&png(uri, "42", false), "file:///v/b.mkv", 42));
        assert!(!matches(b"junk", uri, 42));
    }

    #[test]
    fn missing_entries_miss() {
        let root = std::env::temp_dir().join(format!("stilra-shared-{}", std::process::id()));
        fs::create_dir_all(root.join("large")).unwrap();
        assert!(lookup_in(&root, Path::new("/v/a.mkv"), 1, (8, 8), 1000).is_none());
        let _ = fs::remove_dir_all(root);
    }
}
