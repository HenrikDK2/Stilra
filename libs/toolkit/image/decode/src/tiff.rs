//! Baseline TIFF: first page, 8-bit gray, gray+alpha, RGB, RGBA and palette, strips or
//! tiles, uncompressed, PackBits, LZW or Deflate, optional horizontal predictor.

mod compress;
mod ifd;
mod lzw;
mod pixels;

use crate::{Error, Image};
use ifd::Plan;

/// Decoded unit bytes always allowed, whatever the compressed length.
const FREE_UNIT_BYTES: usize = 1 << 20;

/// Largest expansion of `compression` from compressed to raw bytes.
fn max_expansion(compression: ifd::Compression) -> usize {
    match compression {
        ifd::Compression::None => 1,
        ifd::Compression::PackBits => 64,
        ifd::Compression::Deflate => 1032,
        ifd::Compression::Lzw => 2731,
    }
}

/// Whether `bytes` start with a little- or big-endian TIFF header.
pub fn is_tiff(bytes: &[u8]) -> bool {
    bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*")
}

/// Image dimensions from the first directory, without decoding.
pub fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    ifd::size(bytes)
}

pub fn decode(bytes: &[u8]) -> Result<Image, Error> {
    let plan = ifd::plan(bytes)?;
    let (unit_width, unit_height) = plan.layout.unit;
    let units_across = plan.width.div_ceil(unit_width);
    let total_decoded = if plan.layout.tiled {
        plan.layout
            .units
            .len()
            .checked_mul(unit_width)
            .and_then(|pixels| pixels.checked_mul(unit_height))
            .and_then(|pixels| pixels.checked_mul(plan.samples))
    } else {
        plan.width
            .checked_mul(plan.height)
            .and_then(|pixels| pixels.checked_mul(plan.samples))
    }
    .ok_or("unsupported image dimensions")?;

    if plan.layout.units.len() > 1
        && total_decoded > FREE_UNIT_BYTES
        && total_decoded / max_expansion(plan.compression) > bytes.len()
    {
        return Err("TIFF image larger than its data allows");
    }

    // Validate every strip/tile before allocating the full output pixel plane.
    for (index, &(_, length)) in plan.layout.units.iter().enumerate() {
        let top = index / units_across * unit_height;
        let (_, expected) = unit_metrics(&plan, top)?;
        check_unit_size(expected, length, plan.compression)?;
    }

    let mut image = Image {
        width: plan.width,
        height: plan.height,
        pixels: vec![0; plan.width * plan.height],
    };

    for (index, &(offset, length)) in plan.layout.units.iter().enumerate() {
        let left = index % units_across * unit_width;
        let top = index / units_across * unit_height;
        let data = &bytes[offset..offset + length];
        place(&plan, data, (left, top), &mut image)?;
    }

    Ok(crate::orientation::orient(image, plan.orientation))
}

fn unit_metrics(plan: &Plan, top: usize) -> Result<(usize, usize), Error> {
    let (unit_width, unit_height) = plan.layout.unit;
    // Strips end at the image edge; tiles are always stored whole.
    let rows = if plan.layout.tiled {
        unit_height
    } else {
        unit_height.min(plan.height - top)
    };
    let row_bytes = unit_width
        .checked_mul(plan.samples)
        .ok_or("unsupported image dimensions")?;
    let expected = rows
        .checked_mul(row_bytes)
        .ok_or("unsupported image dimensions")?;

    Ok((row_bytes, expected))
}

fn check_unit_size(
    expected: usize,
    data_len: usize,
    compression: ifd::Compression,
) -> Result<(), Error> {
    // A unit cannot decode to more than its data can expand to: no big up-front buffer.
    if expected > FREE_UNIT_BYTES && expected / max_expansion(compression) > data_len {
        return Err("TIFF unit larger than its data allows");
    }

    Ok(())
}

/// Decodes one strip or tile and writes its visible part at `(left, top)`.
fn place(
    plan: &Plan,
    data: &[u8],
    (left, top): (usize, usize),
    image: &mut Image,
) -> Result<(), Error> {
    let (unit_width, _) = plan.layout.unit;
    let (row_bytes, expected) = unit_metrics(plan, top)?;
    check_unit_size(expected, data.len(), plan.compression)?;

    let mut raw = compress::unit(data, plan.compression, expected)?;

    if plan.horizontal_predictor {
        compress::undo_predictor(&mut raw, row_bytes, plan.samples);
    }

    let visible = unit_width.min(plan.width - left);

    for (offset, samples) in raw.chunks_exact(row_bytes).enumerate() {
        let y = top + offset;

        if y >= plan.height {
            break;
        }

        let start = y * plan.width + left;
        let row = &mut image.pixels[start..start + visible];
        pixels::convert_row(plan, &samples[..visible * plan.samples], row);
    }

    Ok(())
}
