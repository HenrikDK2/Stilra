//! Reduced-size decode of baseline JPEG: the entropy data is read in full, but each 8x8 block
//! goes through a reduced inverse DCT ([`idct`]) straight to 4x4, 2x2 or 1x1 samples, so no
//! full-size plane or RGB buffer exists. Progressive, arithmetic, 12-bit, Adobe-transform and
//! multi-scan files return an error and the caller uses the full decode.

mod entropy;
mod header;
mod idct;
#[cfg(test)]
mod tests;

use super::JpegScale;
use crate::{Error, Image};
use entropy::{Bits, Table};
use header::{Component, Header};

/// Natural (row-major) index of each zigzag position (A.3.6).
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Decodes `source` at `scale` (not `Full`), unoriented.
pub(super) fn decode(source: &[u8], scale: JpegScale) -> Result<Image, Error> {
    let header = header::parse(source)?;

    match scale {
        JpegScale::Half => decode_at(&header, 4),
        JpegScale::Quarter => decode_at(&header, 2),
        JpegScale::Eighth => decode_at(&header, 1),
        JpegScale::Full => Err("full scale is not reduced"),
    }
}

/// One component's reduced samples.
struct Plane {
    samples: Vec<u8>,
    stride: usize,
    /// Samples per block across and down.
    block: (usize, usize),
    /// Zigzag positions to keep: up to the last one inside the `block` corner.
    kept: usize,
}

/// Tables that decode one component's blocks.
struct Coding<'a> {
    dc: &'a Table,
    ac: &'a Table,
    quant: &'a [u16; 64],
}

/// Samples per block of a component with `factor` of `max` sampling at `n` per luma block:
/// subsampled chroma keeps the luma output density where 8 samples allow.
fn block_size(n: usize, max: usize, factor: usize) -> Result<usize, Error> {
    let size = (n * max / factor).min(8);

    if !max.is_multiple_of(factor) || !size.is_power_of_two() {
        return Err("unsupported JPEG sampling");
    }

    Ok(size)
}

fn decode_at(header: &Header, luma: usize) -> Result<Image, Error> {
    let basis = idct::Basis::new();
    let (h_max, v_max) = header.max_sampling();
    let single = header.components.len() == 1;
    // A lone component is coded block by block whatever its sampling factors (A.2.2).
    let factors = |c: &Component| {
        if single {
            (1, 1)
        } else {
            (c.horizontal, c.vertical)
        }
    };
    let (mcu_width, mcu_height) = if single {
        (8, 8)
    } else {
        (8 * h_max, 8 * v_max)
    };
    let (mcu_columns, mcu_rows) = (
        header.width.div_ceil(mcu_width),
        header.height.div_ceil(mcu_height),
    );
    let mut planes = Vec::new();

    for component in &header.components {
        let (h, v) = factors(component);
        let block = if single {
            (luma, luma)
        } else {
            (block_size(luma, h_max, h)?, block_size(luma, v_max, v)?)
        };
        let kept = ZIGZAG
            .iter()
            .rposition(|&at| usize::from(at) % 8 < block.0 && usize::from(at) / 8 < block.1)
            .unwrap_or(0)
            + 1;
        let stride = mcu_columns * h * block.0;
        planes.push(Plane {
            samples: vec![0; stride * mcu_rows * v * block.1],
            stride,
            block,
            kept,
        });
    }

    let coding = header
        .components
        .iter()
        .map(|component| {
            Ok(Coding {
                dc: header.dc(component)?,
                ac: header.ac(component)?,
                quant: &header.quant[component.quant],
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let mut bits = Bits::new(header.scan);
    let mut predictors = vec![0i32; header.components.len()];
    let mut coefficients = [0i32; 64];

    for mcu in 0..mcu_columns * mcu_rows {
        if header.restart > 0 && mcu > 0 && mcu.is_multiple_of(header.restart) {
            bits.restart()?;
            predictors.fill(0);
        }

        let (column, row) = (mcu % mcu_columns, mcu / mcu_columns);

        for (index, component) in header.components.iter().enumerate() {
            let (h, v) = factors(component);
            let plane = &mut planes[index];
            let (width, height) = plane.block;

            for index_in_mcu in 0..h * v {
                coefficients[..8 * height].fill(0);
                let ac = read_block(
                    &mut bits,
                    &coding[index],
                    &mut predictors[index],
                    &mut coefficients,
                    plane.kept,
                )?;
                let left = (column * h + index_in_mcu % h) * width;
                let top = (row * v + index_in_mcu / h) * height;
                let out = &mut plane.samples[top * plane.stride + left..];
                idct::reduced(&basis, &coefficients, plane.block, out, plane.stride, ac);
            }
        }

        if column + 1 == mcu_columns && bits.overrun() {
            return Err("truncated JPEG");
        }
    }

    Ok(convert(header, &planes, 8 / luma, single))
}

/// Decodes one block's coefficients, keeping the zigzag positions below `kept`, dequantised,
/// in natural order. Positions inside the N x N corner past `kept` are never set. Returns
/// whether any AC coefficient was kept.
fn read_block(
    bits: &mut Bits,
    coding: &Coding,
    predictor: &mut i32,
    block: &mut [i32; 64],
    kept: usize,
) -> Result<bool, Error> {
    bits.ensure();
    let size = bits.symbol(coding.dc)?;

    if size > 11 {
        return Err("invalid JPEG DC coefficient");
    }

    if size > 0 {
        *predictor = predictor.wrapping_add(bits.value(size));
    }

    block[0] = predictor.wrapping_mul(i32::from(coding.quant[0]));
    let mut position = 1;
    let mut ac = false;

    while position < 64 {
        bits.ensure();

        let symbol = bits.symbol(coding.ac)?;
        let (run, size) = (usize::from(symbol >> 4), symbol & 15);

        if size == 0 {
            if run != 15 {
                break;
            }

            position += 16;
            continue;
        }

        position += run;

        if position >= 64 {
            return Err("invalid JPEG AC run");
        }

        if position < kept {
            let natural = usize::from(ZIGZAG[position]);
            block[natural] = bits.value(size) * i32::from(coding.quant[position]);
            ac = true;
        } else {
            bits.skip(size);
        }

        position += 1;
    }

    Ok(ac)
}

/// Crops the planes to the reduced image size and converts them to packed RGB; planes coarser
/// than the output repeat their samples.
fn convert(header: &Header, planes: &[Plane], divisor: usize, single: bool) -> Image {
    let (width, height) = (
        header.width.div_ceil(divisor),
        header.height.div_ceil(divisor),
    );
    let (h_max, v_max) = header.max_sampling();
    let (luma_width, luma_height) = (8 / divisor * h_max, 8 / divisor * v_max);
    let mut pixels = Vec::with_capacity(width * height);

    if single {
        for y in 0..height {
            let line = &planes[0].samples[y * planes[0].stride..][..width];
            pixels.extend(line.iter().map(|&l| u32::from_be_bytes([255, l, l, l])));
        }
    } else {
        // Output position to plane position, per component and axis.
        let map = |size: usize, factor: usize, luma: usize, x: usize| x * size * factor / luma;
        let columns: Vec<Vec<usize>> = header
            .components
            .iter()
            .zip(planes)
            .map(|(c, p)| {
                (0..width)
                    .map(|x| map(p.block.0, c.horizontal, luma_width, x))
                    .collect()
            })
            .collect();

        for y in 0..height {
            let lines: Vec<&[u8]> = header
                .components
                .iter()
                .zip(planes)
                .map(|(c, p)| &p.samples[map(p.block.1, c.vertical, luma_height, y) * p.stride..])
                .collect();

            pixels.extend((0..width).map(|x| {
                let sample = |index: usize| lines[index][columns[index][x]];
                idct::ycc_to_rgb(sample(0), sample(1), sample(2))
            }));
        }
    }

    Image {
        width,
        height,
        pixels,
    }
}
