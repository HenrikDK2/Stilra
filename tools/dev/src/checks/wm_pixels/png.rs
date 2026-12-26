//! Validation of the PNG files stilra-image emits (8-bit RGB or RGBA, a single IDAT chunk).

use crate::common::{Result, zlib};
use std::path::Path;

pub fn read_file(path: &Path) -> Result<Vec<u8>> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let regular = std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file());

    if !regular {
        return Err(format!("missing regular file {name}"));
    }

    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn be(bytes: &[u8]) -> usize {
    bytes.iter().fold(0usize, |n, &b| n << 8 | usize::from(b))
}

/// The three chunks in order: IHDR, IDAT, IEND, each with its CRC checked.
fn chunks<'a>(data: &'a [u8], name: &str) -> Result<[&'a [u8]; 3]> {
    let mut offset = 8;
    let mut found: [&[u8]; 3] = [&[]; 3];

    for (slot, kind) in [b"IHDR", b"IDAT", b"IEND"].into_iter().enumerate() {
        let invalid = || format!("invalid {} in {name}", String::from_utf8_lossy(kind));
        let size = be(data.get(offset..offset + 4).unwrap_or_default());
        let start = offset + 4;
        let end = start.checked_add(4 + size).ok_or_else(invalid)?;
        offset = end + 4;

        if offset > data.len()
            || &data[start..start + 4] != kind
            || zlib::crc32(&data[start..end]) as usize != be(&data[end..offset])
        {
            return Err(invalid());
        }

        found[slot] = &data[start + 4..end];
    }

    if offset != data.len() || !found[2].is_empty() {
        return Err(format!("invalid PNG end in {name}"));
    }

    Ok(found)
}

/// The checked file bytes; `diff.png` must also be pure black.
pub fn png(path: &Path, width: usize, height: usize) -> Result<Vec<u8>> {
    let data = read_file(path)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(format!("invalid PNG signature in {name}"));
    }

    let [header, idat, _] = chunks(&data, &name)?;
    let formats = [2u8, 6].map(|color| {
        let mut want = Vec::from((width as u32).to_be_bytes());
        want.extend((height as u32).to_be_bytes());
        want.extend([8, color, 0, 0, 0]);
        want
    });

    if !formats.iter().any(|f| f == header) {
        return Err(format!("unexpected dimensions or format in {name}"));
    }

    let channels = if header[9] == 2 { 3 } else { 4 };
    let stride = width
        .checked_mul(channels)
        .and_then(|n| n.checked_add(1))
        .ok_or("PNG stride out of range")?;
    let size = stride.checked_mul(height).ok_or("PNG size out of range")?;
    let rows = zlib::decompress(idat, size)?;

    if rows.len() != size || rows.iter().step_by(stride).any(|&filter| filter > 4) {
        return Err(format!("invalid PNG scanlines in {name}"));
    }

    // All filters encode black RGB against black neighbors as zero.
    if name == "diff.png"
        && (channels != 3
            || rows
                .chunks(stride)
                .any(|row| row[1..].iter().any(|&b| b != 0)))
    {
        return Err("diff.png is not black".into());
    }

    Ok(data)
}
