//! Baseline and progressive JPEG decoder (8-bit, Huffman coded, 1 or 3 components).

mod bits;
mod exif;
mod options;
mod reduced;
pub(crate) use exif::header_dimensions;
pub(crate) use exif::tiff_orientation;
pub use exif::{Exif, jpeg_metadata};
pub use options::{JpegScale, decode_jpeg};
mod pixels;
mod scan;

use crate::{Error, Image, dimensions};
use bits::{byte, marker, take, word};
use exif::orientation;

/// Start of image.
const SOI: u8 = 0xd8;

/// End of image.
const EOI: u8 = 0xd9;
/// Start of frame, baseline DCT.
const SOF0: u8 = 0xc0;
/// Start of frame, progressive DCT.
const SOF2: u8 = 0xc2;
/// Define Huffman tables.
const DHT: u8 = 0xc4;
/// Define quantization tables.
const DQT: u8 = 0xdb;
/// Start of scan.
const SOS: u8 = 0xda;
/// Define restart interval.
const DRI: u8 = 0xdd;
/// First restart marker; the eight markers `RST0..=RST7` cycle in order.
const RST0: u8 = 0xd0;
/// First application segment (JFIF).
const APP0: u8 = 0xe0;
/// Application segment carrying EXIF metadata.
const APP1: u8 = 0xe1;
/// Application segment carrying the Adobe color transform flag.
const APP14: u8 = 0xee;
/// Last application segment.
const APP15: u8 = 0xef;
/// Comment segment.
const COM: u8 = 0xfe;

/// Only 8-bit sample precision is supported.
const SAMPLE_PRECISION: u8 = 8;

/// Quantization tables and Huffman tables of each class have four slots.
const TABLE_SLOTS: usize = 4;

/// `Decoder::huffman` holds DC tables at `0..4` and AC tables at `4..8`.
const AC_TABLE_BASE: usize = TABLE_SLOTS;

/// Largest supported sampling factor in either direction.
const MAX_SAMPLING_FACTOR: usize = 4;

/// Upper bound on 8x8 blocks allocated for all components of one frame.
const COEFFICIENT_BLOCK_LIMIT: usize = 2_097_152;

/// Blocks a frame may declare beyond what its remaining bytes can plausibly code, so a
/// tiny file cannot reserve the full limit up front. Blocks per remaining byte follow.
const FREE_BLOCKS: usize = 4096;
const BLOCKS_PER_BYTE: usize = 8;

/// Offset of the color transform byte inside an Adobe APP14 segment;
/// transform 0 means the components are stored as RGB.
const ADOBE_TRANSFORM_OFFSET: usize = 11;

/// Coefficient index in natural (row-major) order for each zigzag position.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

pub(super) fn frame_size(source: &[u8]) -> Result<(usize, usize), Error> {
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
            byte(&mut segment)?;
            let height = word(&mut segment)?;
            return Ok((word(&mut segment)?, height));
        }
    }
}

/// Canonical Huffman table as stored in a DHT segment.
#[derive(Default)]
struct HuffmanTable {
    /// Number of codes of each length, 1 to 16 bits.
    counts: [u8; 16],
    /// Symbols ordered by code length, then by code.
    values: Vec<u8>,
}

impl HuffmanTable {
    /// Reads code length counts and symbols for one table from a DHT segment.
    fn read(&mut self, segment: &mut &[u8]) -> Result<(), Error> {
        self.counts.copy_from_slice(take(segment, 16)?);

        // Every code length must leave at least one code free for longer lengths.
        let mut free_codes = 1;

        for &count in &self.counts {
            free_codes = 2 * free_codes - i32::from(count);

            if free_codes <= 0 {
                return Err("invalid Huffman lengths");
            }
        }

        let symbol_count = self.counts.iter().map(|&count| usize::from(count)).sum();

        if symbol_count > 256 {
            return Err("excess Huffman symbols");
        }

        self.values = take(segment, symbol_count)?.to_vec();

        Ok(())
    }
}

/// One color component of the frame and its decoded data.
struct Component {
    id: u8,
    /// Horizontal sampling factor, 1 to 4.
    horizontal: usize,
    /// Vertical sampling factor, 1 to 4.
    vertical: usize,
    /// Quantization table slot.
    quant_table: usize,
    /// Blocks per padded block row (MCU columns times horizontal factor).
    stride: usize,
    /// Blocks per row covering the image, without MCU padding.
    block_columns: usize,
    /// Block rows covering the image, without MCU padding.
    block_rows: usize,
    /// Pixel samples per block; baseline scans fill these directly.
    samples: Vec<u8>,
    /// Coefficients per block; only used by progressive frames until `finish`.
    blocks: Vec<[i32; 64]>,
    /// Lowest successive-approximation bit decoded so far per coefficient;
    /// -1 means no scan has covered the coefficient yet.
    lowest_bit: [i8; 64],
}

/// Decoder state collected from the segments seen so far.
struct Decoder {
    components: Vec<Component>,
    width: usize,
    height: usize,
    /// Largest horizontal sampling factor among components.
    max_horizontal: usize,
    /// Largest vertical sampling factor among components.
    max_vertical: usize,
    /// Minimum coded units per row.
    mcu_columns: usize,
    /// Minimum coded unit rows.
    mcu_rows: usize,
    progressive: bool,
    scale: JpegScale,
    worker_limit: usize,
    /// Scaled DCT basis, see `pixels::matrix`.
    matrix: [[f64; 8]; 8],
    /// Quantization tables in natural order; an all-zero table is undefined.
    quant: [[u16; 64]; TABLE_SLOTS],
    /// DC tables followed by AC tables, see `AC_TABLE_BASE`.
    huffman: [HuffmanTable; 2 * TABLE_SLOTS],
    /// MCUs between restart markers; 0 disables restarts.
    restart_interval: usize,
    /// EXIF orientation, 1 to 8.
    orientation: u8,
    /// Components hold RGB instead of YCbCr.
    rgb: bool,
}

impl Decoder {
    fn new(scale: JpegScale, worker_limit: usize) -> Self {
        Self {
            components: Vec::new(),
            width: 0,
            height: 0,
            max_horizontal: 0,
            max_vertical: 0,
            mcu_columns: 0,
            mcu_rows: 0,
            progressive: false,
            scale,
            worker_limit,
            matrix: pixels::matrix(scale.side()),
            quant: [[0; 64]; TABLE_SLOTS],
            huffman: Default::default(),
            restart_interval: 0,
            orientation: 1,
            rgb: false,
        }
    }

    /// Handles one marker segment; `source` is the data following it, which scans consume.
    fn read_segment(
        &mut self,
        tag: u8,
        mut segment: &[u8],
        source: &mut &[u8],
    ) -> Result<(), Error> {
        match tag {
            SOF0 | SOF2 => {
                self.progressive = tag == SOF2;
                self.start_frame(segment, source.len())
            }
            SOS => self.scan(segment, source),
            DQT => self.define_quant_tables(segment),
            DHT => self.define_huffman_tables(segment),
            DRI => {
                self.restart_interval = word(&mut segment)?;
                Ok(())
            }
            APP1 => {
                if let Some(value) = orientation(segment) {
                    self.orientation = value;
                }

                Ok(())
            }
            APP14 if segment.starts_with(b"Adobe") => {
                self.rgb = segment.get(ADOBE_TRANSFORM_OFFSET) == Some(&0);
                Ok(())
            }
            APP0..=APP15 | COM => Ok(()),
            _ => Err("unsupported JPEG marker"),
        }
    }

    fn define_quant_tables(&mut self, mut segment: &[u8]) -> Result<(), Error> {
        while !segment.is_empty() {
            let spec = byte(&mut segment)?;
            let precision = spec >> 4;
            let table = self
                .quant
                .get_mut(usize::from(spec & 15))
                .ok_or("invalid quantization table")?;

            for position in ZIGZAG {
                table[position] = match precision {
                    0 => u16::from(byte(&mut segment)?),
                    1 => word(&mut segment)? as u16,
                    _ => return Err("invalid DQT precision"),
                };
            }
        }

        Ok(())
    }

    fn define_huffman_tables(&mut self, mut segment: &[u8]) -> Result<(), Error> {
        while !segment.is_empty() {
            let spec = byte(&mut segment)?;
            let class = usize::from(spec >> 4);
            let slot = usize::from(spec & 15);

            if class > 1 || slot >= TABLE_SLOTS {
                return Err("invalid Huffman selector");
            }

            self.huffman[class * AC_TABLE_BASE + slot].read(&mut segment)?;
        }

        Ok(())
    }

    /// Reads the frame header and allocates block storage for each component.
    fn start_frame(&mut self, mut header: &[u8], remaining: usize) -> Result<(), Error> {
        if !self.components.is_empty() || byte(&mut header)? != SAMPLE_PRECISION {
            return Err("unsupported JPEG frame");
        }

        self.height = word(&mut header)?;
        self.width = word(&mut header)?;
        dimensions(self.width, self.height)?;

        let component_count = byte(&mut header)?;

        if component_count != 1 && component_count != 3 {
            return Err("unsupported JPEG components");
        }

        for _ in 0..component_count {
            self.read_component(&mut header)?;
        }

        self.mcu_columns = self.width.div_ceil(self.max_horizontal * 8);
        self.mcu_rows = self.height.div_ceil(self.max_vertical * 8);

        self.allocate_blocks(remaining)
    }

    fn read_component(&mut self, header: &mut &[u8]) -> Result<(), Error> {
        let id = byte(header)?;
        let sampling = byte(header)?;
        let horizontal = usize::from(sampling >> 4);
        let vertical = usize::from(sampling & 15);
        let quant_table = usize::from(byte(header)?);

        let factors = 1..=MAX_SAMPLING_FACTOR;

        if !factors.contains(&horizontal)
            || !factors.contains(&vertical)
            || quant_table >= TABLE_SLOTS
            || self.components.iter().any(|component| component.id == id)
        {
            return Err("invalid JPEG component");
        }

        self.max_horizontal = self.max_horizontal.max(horizontal);
        self.max_vertical = self.max_vertical.max(vertical);
        self.components.push(Component {
            id,
            horizontal,
            vertical,
            quant_table,
            stride: 0,
            block_columns: 0,
            block_rows: 0,
            samples: Vec::new(),
            blocks: Vec::new(),
            lowest_bit: [-1; 64],
        });

        Ok(())
    }

    fn allocate_blocks(&mut self, remaining: usize) -> Result<(), Error> {
        let mut total_blocks = 0;
        let plausible = FREE_BLOCKS.saturating_add(remaining.saturating_mul(BLOCKS_PER_BYTE));

        for component in &mut self.components {
            component.stride = self.mcu_columns * component.horizontal;
            component.block_columns =
                (self.width * component.horizontal).div_ceil(self.max_horizontal * 8);
            component.block_rows =
                (self.height * component.vertical).div_ceil(self.max_vertical * 8);

            let block_count = component.stride * self.mcu_rows * component.vertical;
            total_blocks += block_count;

            if total_blocks > COEFFICIENT_BLOCK_LIMIT.min(plausible) {
                return Err("JPEG coefficient storage limit");
            }

            if self.progressive {
                component.blocks.resize(block_count, [0; 64]);
            } else {
                component
                    .samples
                    .resize(block_count * self.scale.side().pow(2), 0);
            }
        }

        Ok(())
    }
}

/// Decodes a complete JPEG file, applying its EXIF orientation.
pub fn decode(source: &[u8]) -> Result<Image, Error> {
    decode_with(source, JpegScale::Full, usize::MAX)
}

fn decode_with(source: &[u8], scale: JpegScale, workers: usize) -> Result<Image, Error> {
    decode_oriented(source, scale, workers, None)
}

pub(super) fn decode_oriented(
    mut source: &[u8],
    scale: JpegScale,
    workers: usize,
    orientation: Option<u8>,
) -> Result<Image, Error> {
    if marker(&mut source)? != SOI {
        return Err("missing JPEG SOI");
    }

    let mut decoder = Decoder::new(scale, workers.max(1));

    loop {
        let tag = marker(&mut source)?;

        if tag == EOI {
            decoder.orientation = orientation.unwrap_or(decoder.orientation);
            return decoder.finish();
        }

        let segment_length = word(&mut source)?
            .checked_sub(2)
            .ok_or("short JPEG segment")?;
        let segment = take(&mut source, segment_length)?;
        decoder.read_segment(tag, segment, &mut source)?;
    }
}
