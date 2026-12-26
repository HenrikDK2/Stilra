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

pub use stilra_pipewire_codec::meta::{Chunk, HeaderMeta, Point, Region};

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
