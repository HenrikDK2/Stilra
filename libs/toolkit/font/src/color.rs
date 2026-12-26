//! OpenType color bitmap strikes. Noto Color Emoji uses CBLC index format 1
//! and CBDT image format 17 (small glyph metrics followed by a PNG).

use crate::{
    Bitmap, Face, Font, Read,
    read::{TABLE_RECORDS_START, directory_size, table_range},
};
use std::{fs::File, ops::Range, os::unix::fs::FileExt, path::Path, sync::Arc};
use stilra_image_thumbnail::thumbnail::Tile;

#[derive(Clone)]
pub(super) enum Source {
    Embedded,
    File(Arc<File>, Range<usize>),
}

impl Font {
    /// Keep shaping and strike indices resident, reading individual images only
    /// on a cache miss. The opened file pins the version used by those indices.
    pub(super) fn load_color(path: &Path) -> Option<Self> {
        let file = stilra_sys::fs::open_regular_follow_links(path).ok()?;
        let length = usize::try_from(file.metadata().ok()?.len()).ok()?;
        let mut header = [0; TABLE_RECORDS_START];
        file.read_exact_at(&mut header, 0).ok()?;
        let directory = directory_size(&header)?;
        let mut bytes = vec![0; directory];
        file.read_exact_at(&mut bytes, 0).ok()?;
        let images = table_range(&bytes, b"CBDT")?;
        if images.start < directory || images.end > length || length - images.len() > 2 << 20 {
            return None;
        }

        // Omit the large image table and relocate the subsequent SFNT tables.
        bytes.resize(length - images.len(), 0);
        file.read_exact_at(&mut bytes[directory..images.start], directory as u64)
            .ok()?;
        file.read_exact_at(&mut bytes[images.start..], images.end as u64)
            .ok()?;
        for entry in bytes[TABLE_RECORDS_START..directory]
            .as_chunks_mut::<16>()
            .0
        {
            let offset = entry.u32(8)? as usize;
            if &entry[..4] == b"CBDT" {
                entry[12..].fill(0);
            } else if offset >= images.end {
                entry[8..12]
                    .copy_from_slice(&u32::try_from(offset - images.len()).ok()?.to_be_bytes());
            } else if offset.checked_add(entry.u32(12)? as usize)? > images.start {
                return None;
            }
        }

        let mut font = Self::parse_owned(bytes)?;
        Arc::get_mut(&mut font.inner)
            .expect("freshly parsed font has unique Arc")
            .color = Some(Source::File(Arc::new(file), images));
        Some(font)
    }
}

impl Source {
    pub(super) fn raster(&self, face: &Face<'_>, id: u16) -> Option<Bitmap> {
        let (range, ppem) = location(face.font.table(b"CBLC")?, id)?;
        if range.is_empty() || range.len() > 256 * 1024 || ppem == 0 {
            return None;
        }

        let mut bytes;
        let record = match self {
            Self::Embedded => face.font.table(b"CBDT")?.get(range)?,
            Self::File(file, images) => {
                if range.end > images.len() {
                    return None;
                }
                bytes = vec![0; range.len()];
                file.read_exact_at(&mut bytes, (images.start + range.start) as u64)
                    .ok()?;
                &bytes
            }
        };

        let png = record.get(9..)?.get(..record.u32(5)? as usize)?;
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return None;
        }
        let scale = face.px / f32::from(ppem);
        let edge = |value: u8| (f32::from(value) * scale).round().max(1.) as usize;
        let size = (edge(record[1]), edge(record[0]));
        if size.0.checked_mul(size.1)? > 256 * 1024 {
            return None;
        }

        Some(Bitmap {
            left: (record[2] as i8 as f32 * scale).round() as i32,
            top: -(record[3] as i8 as f32 * scale).round() as i32,
            mask: Default::default(),
            color: Some(Arc::new(Tile::decode_fit(png, size, 255 * 255).ok()?)),
        })
    }
}

/// Byte range within CBDT and pixels per em of the first matching strike.
fn location(index: &[u8], id: u16) -> Option<(Range<usize>, u8)> {
    let count = index.u32(4)? as usize;
    for strike in index
        .get(8..)?
        .get(..count.checked_mul(48)?)?
        .as_chunks::<48>()
        .0
    {
        if !(strike.u16(40)?..=strike.u16(42)?).contains(&id) {
            continue;
        }
        let tables = index
            .get(strike.u32(0)? as usize..)?
            .get(..strike.u32(4)? as usize)?;
        let entries = tables.get(..(strike.u32(8)? as usize).checked_mul(8)?)?;
        for entry in entries.as_chunks::<8>().0 {
            let first = entry.u16(0)?;
            if !(first..=entry.u16(2)?).contains(&id) {
                continue;
            }
            let table = tables.get(entry.u32(4)? as usize..)?;
            if table.u16(0)? != 1 || table.u16(2)? != 17 {
                return None;
            }
            let base = table.u32(4)? as usize;
            let at = 8 + 4 * usize::from(id - first);
            let start = base.checked_add(table.u32(at)? as usize)?;
            let end = base.checked_add(table.u32(at + 4)? as usize)?;
            return Some((start..end, strike[45]));
        }
    }
    None
}
