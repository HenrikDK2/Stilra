//! Writers for buffer metadata and chunks (`spa/include/spa/buffer/meta.h`,
//! `buffer.h`).
//!
//! Each writer takes the caller-derived slice of one meta area (or one
//! `spa_chunk`), checks its size and writes little-endian fields in place.
//! No allocation; undersized slices return [`Error::Truncated`].

mod cursor;

pub use cursor::{CursorBitmap, CursorMeta, write_cursor};

use crate::abi::{chunk, meta};
use crate::{Error, Result};

/// `struct spa_point`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// `struct spa_region`: position and size in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// `spa_meta_region_is_valid`: both dimensions non-zero.
    pub fn is_valid(&self) -> bool {
        self.width != 0 && self.height != 0
    }

    /// Bounding region with extents saturated to the SPA range.
    ///
    /// ```text
    /// use stilra_pipewire::meta::Region;
    ///
    /// let first = Region { x: -1, y: 0, width: 2, height: 2 };
    /// let second = Region { x: 2, ..first };
    /// assert_eq!(first.union(second), Region { width: 5, ..first });
    /// ```
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = (i64::from(self.x) + i64::from(self.width))
            .max(i64::from(other.x) + i64::from(other.width));
        let bottom = (i64::from(self.y) + i64::from(self.height))
            .max(i64::from(other.y) + i64::from(other.height));

        Self {
            x,
            y,
            width: u32::try_from(right - i64::from(x)).unwrap_or(u32::MAX),
            height: u32::try_from(bottom - i64::from(y)).unwrap_or(u32::MAX),
        }
    }
}

/// `struct spa_meta_header`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeaderMeta {
    /// `SPA_META_HEADER_FLAG_*`, e.g. [`meta::HEADER_FLAG_CORRUPTED`].
    pub flags: u32,
    pub offset: u32,
    /// Presentation time in ns.
    pub pts: i64,
    pub dts_offset: i64,
    /// Frame sequence number.
    pub seq: u64,
}

/// `struct spa_chunk`: where valid data lies in a buffer data plane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chunk {
    pub offset: u32,
    /// Valid bytes; 0 for a metadata-only frame.
    pub size: u32,
    pub stride: i32,
    /// `SPA_CHUNK_FLAG_*`.
    pub flags: i32,
}

/// Writes a `SPA_META_Header`.
pub fn write_header(area: &mut [u8], header: &HeaderMeta) -> Result<()> {
    let area = sized(area, meta::HEADER_SIZE)?;

    put_u32(area, meta::HEADER_FLAGS, header.flags)?;
    put_u32(area, meta::HEADER_OFFSET, header.offset)?;
    put_bytes(area, meta::HEADER_PTS, &header.pts.to_le_bytes())?;
    put_bytes(
        area,
        meta::HEADER_DTS_OFFSET,
        &header.dts_offset.to_le_bytes(),
    )?;

    put_bytes(area, meta::HEADER_SEQ, &header.seq.to_le_bytes())
}

/// Writes a `SPA_META_VideoCrop` region.
pub fn write_crop(area: &mut [u8], crop: Region) -> Result<()> {
    put_region(area, 0, crop)
}

/// Writes a `SPA_META_VideoDamage` array.
///
/// Invalid (zero-size) input regions are skipped. When the valid regions
/// fit, they are written in order followed by one zeroed end marker if
/// room remains; when they do not fit, their bounding box is written as
/// the single entry. No regions writes only the end marker. Returns the
/// number of regions written, excluding the marker.
pub fn write_damage(area: &mut [u8], damage: &[Region]) -> Result<usize> {
    let capacity = area.len() / meta::REGION_SIZE;

    if capacity == 0 {
        return Err(Error::Truncated);
    }

    let valid = || damage.iter().copied().filter(Region::is_valid);
    let count = valid().count();

    if count > capacity {
        let bounds = valid().reduce(Region::union).unwrap_or_default();
        put_region(area, 0, bounds)?;
        end_marker(area, 1, capacity)?;
        return Ok(1);
    }

    for (index, region) in valid().enumerate() {
        put_region(area, index * meta::REGION_SIZE, region)?;
    }

    end_marker(area, count, capacity)?;

    Ok(count)
}

/// Writes a `struct spa_chunk`.
pub fn write_chunk(target: &mut [u8], value: &Chunk) -> Result<()> {
    let target = sized(target, chunk::SIZE)?;

    put_u32(target, chunk::OFFSET, value.offset)?;
    put_u32(target, chunk::BYTES, value.size)?;
    put_bytes(target, chunk::STRIDE, &value.stride.to_le_bytes())?;

    put_bytes(target, chunk::FLAGS, &value.flags.to_le_bytes())
}

/// Zeroes the entry at `index` when it exists.
fn end_marker(area: &mut [u8], index: usize, capacity: usize) -> Result<()> {
    if index < capacity {
        put_region(area, index * meta::REGION_SIZE, Region::default())?;
    }

    Ok(())
}

fn put_region(area: &mut [u8], offset: usize, region: Region) -> Result<()> {
    put_bytes(area, offset + meta::REGION_X, &region.x.to_le_bytes())?;
    put_bytes(area, offset + meta::REGION_Y, &region.y.to_le_bytes())?;
    put_u32(area, offset + meta::REGION_WIDTH, region.width)?;

    put_u32(area, offset + meta::REGION_HEIGHT, region.height)
}

/// The first `size` bytes of `area`, or [`Error::Truncated`].
fn sized(area: &mut [u8], size: usize) -> Result<&mut [u8]> {
    area.get_mut(..size).ok_or(Error::Truncated)
}

fn put_u32(area: &mut [u8], offset: usize, value: u32) -> Result<()> {
    put_bytes(area, offset, &value.to_le_bytes())
}

fn put_bytes(area: &mut [u8], offset: usize, bytes: &[u8]) -> Result<()> {
    let end = offset.checked_add(bytes.len()).ok_or(Error::Truncated)?;
    let target = area.get_mut(offset..end).ok_or(Error::Truncated)?;
    target.copy_from_slice(bytes);

    Ok(())
}
