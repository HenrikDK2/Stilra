//! Baseline and progressive JPEG (8-bit, 1 or 3 components) through `zune-jpeg`, plus the
//! reduced-size output and EXIF orientation it does not provide.

mod bits;
mod exif;
mod options;
mod scaled;

pub(crate) use exif::tiff_orientation;
pub use exif::{Exif, jpeg_metadata};
pub use options::{JpegScale, decode_jpeg};

use crate::{Error, Image, dimensions};
use bits::{byte, marker, take, without_stray_bytes, word};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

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
    sampling: [(usize, usize); 3],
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

/// Borrowed JPEG header reused across size checks, EXIF preview and full fallback.
pub struct JpegFrame<'a> {
    source: &'a [u8],
    segment: &'a [u8],
    exif: Option<Exif<'a>>,
}

#[cfg(test)]
thread_local! {static WALKS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

impl<'a> JpegFrame<'a> {
    pub fn parse(source: &'a [u8]) -> Result<Self, Error> {
        #[cfg(test)]
        WALKS.set(WALKS.get() + 1);
        let mut input = source
            .strip_prefix(crate::JPEG_SOI)
            .ok_or("missing JPEG signature")?;
        let mut frame = None;
        let mut exif = None;
        loop {
            let code = match marker(&mut input) {
                Ok(code) => code,
                Err(_) if frame.is_some() => break,
                Err(err) => return Err(err),
            };
            if matches!(code, SOS | EOI) {
                break;
            }

            let segment = match word(&mut input).and_then(|len| {
                take(
                    &mut input,
                    len.checked_sub(2).ok_or("invalid JPEG segment")?,
                )
            }) {
                Ok(s) => s,
                Err(_) if frame.is_some() => break,
                Err(err) => return Err(err),
            };

            if matches!(code, SOF0 | SOF2) && frame.replace(segment).is_some() {
                return Err("duplicate JPEG frame");
            }
            if code == APP1 && exif.is_none() {
                exif = exif::parse_segment(segment);
            }
            if code == 0xdb {
                validate_quantization(segment)?;
            }
        }

        let segment = frame.ok_or("missing JPEG frame")?;
        if segment.len() < 5 {
            return Err("truncated JPEG");
        }

        Ok(Self {
            source,
            segment,
            exif,
        })
    }
    pub fn size(&self) -> (usize, usize) {
        let pair = |at| usize::from(u16::from_be_bytes([self.segment[at], self.segment[at + 1]]));
        (pair(3), pair(1))
    }
    pub fn exif(&self) -> Option<Exif<'a>> {
        self.exif
    }

    fn frame(&self) -> Result<Frame, Error> {
        let mut segment = self.segment;
        let precision = byte(&mut segment)?;
        let height = word(&mut segment)?;
        let width = word(&mut segment)?;
        let components = byte(&mut segment)?;
        if !matches!(components, 1 | 3) {
            return Err("unsupported JPEG frame");
        }

        let mut sampling = [(0, 0); 3];

        for sample in &mut sampling[..usize::from(components)] {
            let component = take(&mut segment, 3)?;
            let factors = 1..=MAX_SAMPLING_FACTOR;
            let (h, v) = (
                usize::from(component[1] >> 4),
                usize::from(component[1] & 15),
            );

            if !factors.contains(&h) || !factors.contains(&v) {
                return Err("invalid JPEG component");
            }

            *sample = (h, v);
        }

        Ok(Frame {
            width,
            height,
            precision,
            components,
            sampling,
        })
    }
    pub fn decode(&self, scale: JpegScale, orientation: Option<u8>) -> Result<Image, Error> {
        decode_frame(self, scale, orientation)
    }
}

fn validate_quantization(mut segment: &[u8]) -> Result<(), Error> {
    while !segment.is_empty() {
        let width = match byte(&mut segment)? >> 4 {
            0 => 1,
            1 => 2,
            _ => return Err("invalid JPEG table"),
        };
        if take(&mut segment, 64 * width)?
            .chunks_exact(width)
            .any(|v| v.iter().all(|&b| b == 0))
        {
            return Err("zero JPEG quantization step");
        }
    }
    Ok(())
}

pub fn frame_size(source: &[u8]) -> Result<(usize, usize), Error> {
    JpegFrame::parse(source)?
        .frame()
        .map(|frame| (frame.width, frame.height))
}

/// Decodes a complete JPEG file, applying its EXIF orientation.
pub fn decode(source: &[u8]) -> Result<Image, Error> {
    decode_oriented(source, JpegScale::Full, usize::MAX, None)
}

pub fn decode_oriented(
    source: &[u8],
    scale: JpegScale,
    _workers: usize,
    orientation: Option<u8>,
) -> Result<Image, Error> {
    JpegFrame::parse(source)?.decode(scale, orientation)
}

fn decode_frame(
    jpeg: &JpegFrame<'_>,
    scale: JpegScale,
    orientation: Option<u8>,
) -> Result<Image, Error> {
    let source = jpeg.source;
    let header = jpeg.frame()?;

    if header.precision != SAMPLE_PRECISION || !matches!(header.components, 1 | 3) {
        return Err("unsupported JPEG frame");
    }

    dimensions(header.width, header.height)?;

    let plausible = FREE_BLOCKS.saturating_add(source.len().saturating_mul(BLOCKS_PER_BYTE));

    if header.blocks() > COEFFICIENT_BLOCK_LIMIT.min(plausible) {
        return Err("JPEG coefficient storage limit");
    }

    let orientation = orientation
        .or_else(|| jpeg.exif().and_then(|exif| exif.orientation))
        .unwrap_or(1);

    // At half scale the 8x8 chroma transform costs more than full decode plus reduce.
    let reduced = matches!(scale, JpegScale::Quarter | JpegScale::Eighth);
    // opt-switch: owner=lead since=2026-12-17
    let dct_scale = stilra_sys::opt!("jpeg-dct-scale");

    if reduced
        && dct_scale
        && let Ok(image) = scaled::decode(source, scale)
    {
        stilra_sys::opt_active!("jpeg-dct-scale");
        return Ok(crate::orientation::orient(image, orientation));
    }

    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(header.width)
        .set_max_height(header.height)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let tidy = without_stray_bytes(source);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&*tidy), options);
    let rgb = decoder.decode().map_err(|_| "invalid JPEG data")?;
    let (width, height) = decoder.dimensions().ok_or("invalid JPEG data")?;

    if (width, height) != (header.width, header.height) || rgb.len() != width * height * 3 {
        return Err("invalid JPEG data");
    }

    drop(decoder);
    if scale == JpegScale::Full {
        return Ok(crate::orientation::pack::<3>(
            &rgb,
            (width, height),
            orientation,
        ));
    }

    let (width, height, pixels) = reduce(&rgb, width, height, scale.divisor());
    drop(rgb);
    Ok(crate::orientation::orient(
        Image {
            width,
            height,
            pixels,
        },
        orientation,
    ))
}

/// Packs RGB bytes, averaging `divisor` x `divisor` blocks; edge blocks average the pixels
/// they have. Reduced output never holds a full-size packed copy.
fn reduce(rgb: &[u8], width: usize, height: usize, divisor: usize) -> (usize, usize, Vec<u32>) {
    let pack = |r: u32, g: u32, b: u32| u32::from_be_bytes([255, r as u8, g as u8, b as u8]);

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

#[test]
fn preview_metadata_and_bounded_decode_walk_header_once_each() {
    let bytes = include_bytes!("../../tests/images/2x2-progressive.jpg");
    WALKS.set(0);
    assert_eq!(crate::ImageMetadata::read(bytes).unwrap().width, 33);
    assert_eq!(WALKS.get(), 1);
    assert_eq!(
        crate::Preview::decode(bytes, 4).unwrap().source_size,
        (33, 17)
    );
    assert_eq!(WALKS.get(), 2);
    assert_eq!(crate::decode_within(bytes, 561).unwrap().pixels.len(), 561);
    assert_eq!(WALKS.get(), 3);
}
