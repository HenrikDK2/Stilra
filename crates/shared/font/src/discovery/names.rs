//! Decoding of strings from the OpenType `name` table.

use crate::Read;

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
