//! Validate strip and tile dimensions, counts and byte ranges.
use super::*;

pub(super) fn layout(
    directory: &Directory<'_>,
    width: usize,
    height: usize,
) -> Result<Layout, Error> {
    let tiled = directory.entry(TAG_TILE_OFFSETS).is_some();

    let (unit, offsets, counts) = if tiled {
        let unit = (
            directory.required(TAG_TILE_WIDTH)?,
            directory.required(TAG_TILE_HEIGHT)?,
        );
        (unit, TAG_TILE_OFFSETS, TAG_TILE_COUNTS)
    } else {
        let rows = directory.single(TAG_ROWS_PER_STRIP)?.unwrap_or(height);
        (
            (width, rows.min(height)),
            TAG_STRIP_OFFSETS,
            TAG_STRIP_COUNTS,
        )
    };

    dimensions(unit.0, unit.1)?;

    let tiles_across = width.div_ceil(unit.0);
    let tiles_down = height.div_ceil(unit.1);

    if tiled {
        let total_width = tiles_across
            .checked_mul(unit.0)
            .ok_or("unsupported image dimensions")?;
        let total_height = tiles_down
            .checked_mul(unit.1)
            .ok_or("unsupported image dimensions")?;
        dimensions(total_width, total_height)?;
    }

    let expected = tiles_across
        .checked_mul(tiles_down)
        .ok_or("unsupported image dimensions")?;
    let offsets = directory.values(offsets)?.ok_or("missing tiff offsets")?;
    let counts = directory
        .values(counts)?
        .ok_or("missing tiff byte counts")?;

    if offsets.len() != expected || counts.len() != expected {
        return Err("inconsistent tiff unit count");
    }

    let units = offsets
        .into_iter()
        .zip(counts)
        .map(|(offset, length)| {
            let (offset, length) = (offset as usize, length as usize);
            let end = offset.checked_add(length).ok_or("truncated tiff")?;

            if end > directory.bytes.len() {
                return Err("truncated tiff");
            }

            Ok((offset, length))
        })
        .collect::<Result<_, Error>>()?;

    Ok(Layout { unit, tiled, units })
}
