//! Baseline and progressive JPEG (8-bit, 1 or 3 components) through `zune-jpeg`, plus the
//! reduced-size output and EXIF orientation it does not provide.

mod bits;
mod exif;
mod options;
pub(crate) use exif::header_dimensions;
pub(crate) use exif::tiff_orientation;
pub use exif::{Exif, jpeg_metadata};
pub use options::{JpegScale, decode_jpeg};

use crate::{Error, Image, dimensions};
use bits::{byte, marker, take, word};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// Start of image.
const SOI: u8 = 0xd8;
/// End of image.
const EOI: u8 = 0xd9;
/// Start of frame, baseline DCT.
const SOF0: u8 = 0xc0;
/// Start of frame, progressive DCT.
const SOF2: u8 = 0xc2;
/// Start of scan.
const SOS: u8 = 0xda;
/// Application segment carrying EXIF metadata.
const APP1: u8 = 0xe1;

/// Only 8-bit sample precision is supported.
const SAMPLE_PRECISION: u8 = 8;

/// Largest supported sampling factor in either direction.
const MAX_SAMPLING_FACTOR: usize = 4;

/// Upper bound on 8x8 blocks of all components of one frame.
const COEFFICIENT_BLOCK_LIMIT: usize = 2_097_152;

/// Blocks a frame may declare beyond what its file size can plausibly code, so a tiny
/// file cannot make the decoder allocate the full limit; blocks per file byte follow.
const FREE_BLOCKS: usize = 4096;
const BLOCKS_PER_BYTE: usize = 8;

/// Frame header fields the decoder is gated on.
struct Frame {
    width: usize,
    height: usize,
    precision: u8,
    components: u8,
    /// Horizontal and vertical sampling factor of each component.
    sampling: Vec<(usize, usize)>,
}

impl Frame {
    /// 8x8 blocks of coded storage, MCU padding included.
    fn blocks(&self) -> usize {
        let max_h = self.sampling.iter().map(|s| s.0).max().unwrap_or(1);
        let max_v = self.sampling.iter().map(|s| s.1).max().unwrap_or(1);
        let mcu_columns = self.width.div_ceil(max_h * 8);
        let mcu_rows = self.height.div_ceil(max_v * 8);

        self.sampling
            .iter()
            .map(|&(h, v)| mcu_columns * h * mcu_rows * v)
            .sum()
    }
}

fn frame(source: &[u8]) -> Result<Frame, Error> {
    let mut input = source
        .strip_prefix(crate::JPEG_SOI)
        .ok_or("missing JPEG signature")?;

    loop {
        let code = marker(&mut input)?;

        if matches!(code, SOS | EOI) {
            return Err("missing JPEG frame");
        }

        let length = word(&mut input)?
            .checked_sub(2)
            .ok_or("invalid JPEG segment")?;
        let mut segment = take(&mut input, length)?;

        if matches!(code, SOF0 | SOF2) {
            let precision = byte(&mut segment)?;
            let height = word(&mut segment)?;
            let width = word(&mut segment)?;
            let components = byte(&mut segment)?;
            let mut sampling = Vec::new();

            for _ in 0..components {
                let component = take(&mut segment, 3)?;
                let factors = 1..=MAX_SAMPLING_FACTOR;
                let (h, v) = (
                    usize::from(component[1] >> 4),
                    usize::from(component[1] & 15),
                );

                if !factors.contains(&h) || !factors.contains(&v) {
                    return Err("invalid JPEG component");
                }

                sampling.push((h, v));
            }

            return Ok(Frame {
                width,
                height,
                precision,
                components,
                sampling,
            });
        }
    }
}

pub(super) fn frame_size(source: &[u8]) -> Result<(usize, usize), Error> {
    frame(source).map(|frame| (frame.width, frame.height))
}

/// Decodes a complete JPEG file, applying its EXIF orientation.
pub fn decode(source: &[u8]) -> Result<Image, Error> {
    decode_oriented(source, JpegScale::Full, usize::MAX, None)
}

pub(super) fn decode_oriented(
    source: &[u8],
    scale: JpegScale,
    _workers: usize,
    orientation: Option<u8>,
) -> Result<Image, Error> {
    let header = frame(source).map_err(|_| "missing JPEG SOI")?;

    if header.precision != SAMPLE_PRECISION || !matches!(header.components, 1 | 3) {
        return Err("unsupported JPEG frame");
    }

    dimensions(header.width, header.height)?;

    let plausible = FREE_BLOCKS.saturating_add(source.len().saturating_mul(BLOCKS_PER_BYTE));

    if header.blocks() > COEFFICIENT_BLOCK_LIMIT.min(plausible) {
        return Err("JPEG coefficient storage limit");
    }

    let orientation = orientation
        .or_else(|| jpeg_metadata(source).and_then(|exif| exif.orientation))
        .unwrap_or(1);

    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(header.width)
        .set_max_height(header.height)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(source), options);
    let rgb = decoder.decode().map_err(|_| "invalid JPEG data")?;
    let (width, height) = decoder.dimensions().ok_or("invalid JPEG data")?;

    if (width, height) != (header.width, header.height) || rgb.len() != width * height * 3 {
        return Err("invalid JPEG data");
    }

    // Packing and orientation allocate images; release each earlier representation
    // as soon as the next stage no longer needs it.
    drop(decoder);
    let (width, height, pixels) = reduce(&rgb, width, height, scale.divisor());
    drop(rgb);

    Ok(orient(width, height, pixels, orientation))
}

/// Packs RGB bytes, averaging `divisor` x `divisor` blocks; edge blocks average the pixels
/// they have. Reduced output never holds a full-size packed copy.
fn reduce(rgb: &[u8], width: usize, height: usize, divisor: usize) -> (usize, usize, Vec<u32>) {
    let pack = |r: u32, g: u32, b: u32| u32::from_be_bytes([255, r as u8, g as u8, b as u8]);

    if divisor == 1 {
        let pixels = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| pack(p[0].into(), p[1].into(), p[2].into()))
            .collect();
        return (width, height, pixels);
    }

    let (out_width, out_height) = (width.div_ceil(divisor), height.div_ceil(divisor));
    let mut sums = vec![[0u32; 3]; out_width];
    let mut out = Vec::with_capacity(out_width * out_height);

    for block_y in 0..out_height {
        sums.fill([0; 3]);
        let rows = (block_y * divisor..((block_y + 1) * divisor).min(height)).len() as u32;

        for y in block_y * divisor..((block_y + 1) * divisor).min(height) {
            let line = &rgb[y * width * 3..(y + 1) * width * 3];

            for (sum, block) in sums.iter_mut().zip(line.chunks(divisor * 3)) {
                for p in block.as_chunks::<3>().0 {
                    sum[0] += u32::from(p[0]);
                    sum[1] += u32::from(p[1]);
                    sum[2] += u32::from(p[2]);
                }
            }
        }

        for (block_x, sum) in sums.iter().enumerate() {
            let count = rows
                * ((block_x + 1) * divisor)
                    .min(width)
                    .saturating_sub(block_x * divisor) as u32;
            let mean = |total: u32| (total + count / 2) / count;
            out.push(pack(mean(sum[0]), mean(sum[1]), mean(sum[2])));
        }
    }

    (out_width, out_height, out)
}

fn orient(width: usize, height: usize, pixels: Vec<u32>, orientation: u8) -> Image {
    if orientation <= 1 || orientation > 8 {
        return Image {
            width,
            height,
            pixels,
        };
    }

    let (out_width, out_height) = if orientation >= 5 {
        (height, width)
    } else {
        (width, height)
    };
    let mut output = vec![0; pixels.len()];

    for (index, pixel) in pixels.into_iter().enumerate() {
        let dest = crate::orientation::index(
            orientation,
            (width, height),
            index % width,
            index / width,
            out_width,
        );
        output[dest] = pixel;
    }

    Image {
        width: out_width,
        height: out_height,
        pixels: output,
    }
}
