//! Read-only lookup in the freedesktop shared thumbnail cache.
//!
//! Entries are trusted only when their `Thumb::URI` and `Thumb::MTime` text chunks match
//! the file. This module never writes there.

use std::{io::Read, path::Path};

use stilra_image_thumbnail::thumbnail::Tile;
use stilra_os_api::xdg;
use stilra_sys::fs::open_regular;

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
    if !path.is_absolute() {
        return None;
    }

    let gio = stilra_file_uri::encode_gio(path);
    lookup_uri(root, &gio, mtime, size, pixels).or_else(|| {
        // Other thumbnailers may use the strict URI. Avoid duplicate I/O.
        let strict = uri(path)?;
        if strict == gio {
            return None;
        }
        lookup_uri(root, &strict, mtime, size, pixels)
    })
}

fn lookup_uri(
    root: &Path,
    uri: &str,
    mtime: i64,
    size: (usize, usize),
    pixels: usize,
) -> Option<Tile> {
    let name = format!("{}.png", super::md5::hex(uri.as_bytes()));

    SIZES.iter().find_map(|directory| {
        let file = open_regular(&root.join(directory).join(&name)).ok()?;

        let mut bytes = Vec::new();
        file.take(MAX_ENTRY + 1).read_to_end(&mut bytes).ok()?;

        (bytes.len() as u64 <= MAX_ENTRY && matches(&bytes, uri, mtime))
            .then(|| Tile::decode(&bytes, size, pixels).ok())?
    })
}

/// `file://` URI with RFC 3986 percent-encoding of everything but unreserved bytes and `/`.
pub(super) fn uri(path: &Path) -> Option<String> {
    path.is_absolute().then(|| stilra_file_uri::encode(path))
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
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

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
    fn encodes_strict_decoder_uri() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

        let cases: &[(&[u8], Option<&str>)] = &[
            (b"/", Some("file:///")),
            (b"/azAZ09-._~/literal", Some("file:///azAZ09-._~/literal")),
            ("/a b/é.mkv".as_bytes(), Some("file:///a%20b/%C3%A9.mkv")),
            (b"/a%#?\\\xff\0", Some("file:///a%25%23%3F%5C%FF%00")),
            (b"//a//b", Some("file:////a//b")),
            (b"", None),
            (b"rel", None),
            (b"../rel", None),
        ];

        for &(path, expected) in cases {
            assert_eq!(
                uri(Path::new(OsStr::from_bytes(path))).as_deref(),
                expected,
                "{path:?}"
            );
        }
    }

    #[test]
    fn gio_punctuation_only_changes_the_shared_cache_key() {
        let path = Path::new("/a (b)+c,d;=@!.mkv");
        assert_eq!(
            stilra_file_uri::encode_gio(path),
            "file:///a%20(b)+c,d%3B=@!.mkv"
        );
        assert_eq!(
            uri(path).unwrap(),
            "file:///a%20%28b%29%2Bc%2Cd%3B%3D%40%21.mkv"
        );
    }

    #[test]
    fn requires_matching_uri_and_mtime() {
        let uri = "file:///v/a.mkv";
        assert!(matches(&png(uri, "42", true), uri, 42));
        assert!(!matches(&png(uri, "42", false), uri, 43));
        assert!(!matches(&png(uri, "42", false), "file:///v/b.mkv", 42));
        assert!(!matches(b"junk", uri, 42));
    }
}
