//! Decoding of strings from the OpenType `name` table.

use super::{Record, file_stamp};
use crate::{
    Read,
    read::{TABLE_RECORDS_START, directory_size, table_range},
};
use std::{
    io::{self, Read as _},
    os::unix::fs::FileExt,
    path::Path,
};

// `name` table name ids.
pub(super) const NAME_FAMILY: u16 = 1;
pub(super) const NAME_SUBFAMILY: u16 = 2;
pub(super) const NAME_TYPOGRAPHIC_FAMILY: u16 = 16;
pub(super) const NAME_TYPOGRAPHIC_SUBFAMILY: u16 = 17;

// `name` table platforms and the preferred Windows language.
const PLATFORM_UNICODE: u16 = 0;
const PLATFORM_MACINTOSH: u16 = 1;
const PLATFORM_WINDOWS: u16 = 3;
const LANGUAGE_ENGLISH_US: u16 = 0x409;

/// Size of one `name` table name record.
const NAME_RECORD_SIZE: usize = 12;

/// The best decodable string for a name id, preferring US English Windows,
/// then Unicode, then Macintosh records.
pub(super) fn name(names: &[u8], id: u16) -> Option<String> {
    let strings = names.offset(4)?;
    let mut best: Option<(u8, String)> = None;

    for index in 0..names.u16(2)? as usize {
        let record = names.get(6 + NAME_RECORD_SIZE * index..)?;

        if record.u16(6)? != id {
            continue;
        }

        let platform = record.u16(0)?;
        let length = record.u16(8)? as usize;
        let offset = record.u16(10)? as usize;
        let bytes = strings.get(offset..)?.get(..length)?;
        let Some(value) = decode_name(platform, bytes) else {
            continue;
        };

        let rank = if platform == PLATFORM_WINDOWS && record.u16(4)? == LANGUAGE_ENGLISH_US {
            3
        } else if platform == PLATFORM_UNICODE {
            2
        } else {
            1
        };

        if best.as_ref().is_none_or(|(best_rank, _)| rank > *best_rank) {
            best = Some((rank, value));
        }
    }

    best.map(|(_, value)| value)
}

/// Decode a name string: UTF-16BE for Unicode and Windows, else Macintosh as UTF-8.
fn decode_name(platform: u16, bytes: &[u8]) -> Option<String> {
    match platform {
        PLATFORM_UNICODE | PLATFORM_WINDOWS => {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_be_bytes(*pair))
                .collect();
            String::from_utf16(&units).ok()
        }
        PLATFORM_MACINTOSH => std::str::from_utf8(bytes).ok().map(str::to_owned),
        _ => None,
    }
}

/// Cache unsupported or partial content by stamp. Retry transient I/O errors on the next scan.
pub(super) fn read_record(path: &Path, stamp: &str, length: u64) -> io::Result<Option<Record>> {
    let mut file = stilra_sys::fs::open_regular_follow_links(path)?;
    let changed = || io::Error::other("font changed while indexing");
    if file_stamp(&file.metadata()?) != stamp {
        return Err(changed());
    }
    if length < TABLE_RECORDS_START as u64 {
        return Ok(None);
    }

    let mut header = [0; TABLE_RECORDS_START];
    file.read_exact(&mut header)?;
    let Some(directory_size) = directory_size(&header).filter(|&size| size as u64 <= length) else {
        return Ok(None);
    };

    let mut directory = Vec::from(header);
    directory.resize(directory_size, 0);
    file.read_exact(&mut directory[TABLE_RECORDS_START..])?;

    let glyphs = table_range(&directory, b"glyf").or_else(|| table_range(&directory, b"CBDT"));
    let Some(names) = table_range(&directory, b"name").filter(|names| {
        names.end as u64 <= length && glyphs.is_some_and(|range| range.end as u64 <= length)
    }) else {
        return Ok(None);
    };

    // Index only names. The outlines and other tables are loaded if a face is used.
    let mut data = vec![0; names.len()];
    file.read_exact_at(&mut data, names.start as u64)?;
    if file_stamp(&file.metadata()?) != stamp {
        return Err(changed());
    }

    Ok(name(&data, NAME_FAMILY).map(|legacy| Record {
        family: name(&data, NAME_TYPOGRAPHIC_FAMILY).unwrap_or_else(|| legacy.clone()),
        style: name(&data, NAME_TYPOGRAPHIC_SUBFAMILY)
            .or_else(|| name(&data, NAME_SUBFAMILY))
            .unwrap_or_default(),
        aliases: legacy,
        stamp: stamp.to_owned(),
    }))
}
