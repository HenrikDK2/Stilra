//! Panel font discovery, OpenType outlines and horizontal text layout.
mod bitmap;
mod gvar;
mod layout;
mod outline;
mod positioning;
mod variation;
pub use bitmap::{Bitmap, GlyphCache};
pub use layout::{Face, Glyph, Layout, Line};
mod discovery;
pub use discovery::FontIndex;
mod read;
use read::{Read, table};
use std::sync::Arc;

#[derive(Clone)]
pub struct Font {
    data: Arc<[u8]>,
    cmap: usize,
    units: u16,
    metrics: u16,
    count: u16,
}

impl Font {
    pub fn parse(data: impl Into<Arc<[u8]>>) -> Option<Self> {
        let data = data.into();
        let cmap = table(&data, b"cmap")?;
        let mut best = None;
        for i in 0..cmap.u16(2)? as usize {
            let at = 4 + 8 * i;
            let platform = cmap.u16(at)?;
            if platform != 0 && !(platform == 3 && matches!(cmap.u16(at + 2)?, 1 | 10)) {
                continue;
            }
            let subtable = cmap.get(cmap.u32(at + 4)? as usize..)?;
            let format = subtable.u16(0)?;
            if matches!(format, 4 | 12)
                && best.is_none_or(|(previous_format, _)| format > previous_format)
            {
                best = Some((format, subtable.as_ptr() as usize - data.as_ptr() as usize));
            }
        }
        let units = table(&data, b"head")?.u16(18)?;
        let metrics = table(&data, b"hhea")?.u16(34)?;
        let count = table(&data, b"maxp")?.u16(4)?;
        table(&data, b"glyf")?;
        table(&data, b"loca")?;
        table(&data, b"hmtx")?;
        (units > 0 && metrics > 0 && metrics <= count).then_some(Self {
            data,
            cmap: best?.1,
            units,
            metrics,
            count,
        })
    }

    pub(crate) fn table(&self, tag: &[u8; 4]) -> Option<&[u8]> {
        table(&self.data, tag)
    }

    pub fn units_per_em(&self) -> u16 {
        self.units
    }

    /// Ascender, signed descender, and line gap in pixels.
    pub fn line_metrics(&self, px: f32) -> (f32, f32, f32) {
        let table = self.table(b"hhea").unwrap_or_default();
        let scale = px / self.units as f32;
        (
            table.i16(4).unwrap_or(0) as f32 * scale,
            table.i16(6).unwrap_or(0) as f32 * scale,
            table.i16(8).unwrap_or(0) as f32 * scale,
        )
    }

    pub fn glyph(&self, ch: char) -> Option<u16> {
        let codepoint = ch as u32;
        let table = &self.data[self.cmap..];
        let id = if table.u16(0)? == 12 {
            let count = table.u32(12)? as usize;
            let groups = table.get(16..)?.get(..12 * count)?;
            let i = (0..count).binary_first(|i| groups.u32(i * 12 + 4).unwrap_or(0) >= codepoint);
            let start = groups.u32(i * 12)?;
            u16::try_from(
                groups
                    .u32(i * 12 + 8)?
                    .checked_add(codepoint.checked_sub(start)?)?,
            )
            .ok()?
        } else {
            let codepoint = u16::try_from(codepoint).ok()?;
            let count = table.u16(6)? as usize / 2;
            let i = (0..count).binary_first(|i| table.u16(14 + i * 2).unwrap_or(0) >= codepoint);
            if i == count {
                return None;
            }
            let start = table.u16(16 + 2 * count + 2 * i)?;
            let offset = codepoint.checked_sub(start)?;
            let delta = table.u16(16 + 4 * count + 2 * i)?;
            let at = 16 + 6 * count + 2 * i;
            let range = table.u16(at)?;
            let base = if range == 0 {
                codepoint
            } else {
                let glyph = table.u16(at + range as usize + offset as usize * 2)?;
                if glyph == 0 {
                    return None;
                }
                glyph
            };
            base.wrapping_add(delta)
        };
        (id > 0 && id < self.count).then_some(id)
    }
}

trait BinaryFirst {
    fn binary_first(self, predicate: impl Fn(usize) -> bool) -> usize;
}

impl BinaryFirst for std::ops::Range<usize> {
    fn binary_first(self, predicate: impl Fn(usize) -> bool) -> usize {
        let (mut lo, mut hi) = (self.start, self.end);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if predicate(mid) {
                hi = mid
            } else {
                lo = mid + 1
            }
        }
        lo
    }
}
