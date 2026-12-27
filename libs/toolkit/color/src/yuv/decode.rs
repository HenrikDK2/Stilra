use super::format::YuvFormat;
use super::siting::{Blend, ChromaSiting};
use crate::{YCbCrCoefficients, YCbCrRange, ycbcr_to_rgb};
use std::ops::Range;

/// Coefficient precision: Q16 keeps 10-bit codes within i32 products.
const FIXED_SHIFT: u32 = 16;
const FIXED_ONE: f32 = (1u32 << FIXED_SHIFT) as f32;
const ROUNDING: i32 = 1 << (FIXED_SHIFT - 1);

/// Plane rows of one image, tightly packed (each row `YuvFormat::row_bytes` long).
///
/// Planes need to hold only the rows a decode reads
/// ([`YuvDecoder::source_rows`]); the others may stay unfilled.
pub struct YuvImage<'a> {
    format: YuvFormat,
    width: usize,
    height: usize,
    planes: [&'a [u8]; 3],
}

impl<'a> YuvImage<'a> {
    /// Packed YUYV needs even width. Planar 4:2:0 needs both axes even.
    /// Decoding checks the dimensions and requested slices together.
    pub fn new(format: YuvFormat, width: usize, height: usize, planes: [&'a [u8]; 3]) -> Self {
        Self {
            format,
            width,
            height,
            planes,
        }
    }

    fn row(&self, plane: usize, row: usize) -> &'a [u8] {
        let bytes = self.format.row_bytes(plane, self.width);

        &self.planes[plane][row * bytes..(row + 1) * bytes]
    }
}

/// Decodes rows of Y'CbCr images to electrical RGB with one matrix and range.
/// Owns its row buffers; reuse one decoder across frames.
pub struct YuvDecoder {
    format: YuvFormat,
    siting: ChromaSiting,
    luma_offset: i32,
    chroma_offset: i32,
    luma_gain: i32,
    red_from_cr: i32,
    green_from_cb: i32,
    green_from_cr: i32,
    blue_from_cb: i32,
    luma: Vec<i32>,
    /// Cb and Cr of the current chroma row, at half luma width.
    chroma: [Vec<i32>; 2],
    /// The chroma row below, while blending vertically.
    upper: [Vec<i32>; 2],
    /// Chroma rows at luma width.
    full: [Vec<i32>; 2],
    /// Per luma column: the chroma samples blended, for the current width.
    columns: Vec<Blend>,
}

impl YuvDecoder {
    /// Offsets and gains follow `format`'s bit depth; decode only images of
    /// that bit depth.
    pub fn new(
        format: YuvFormat,
        coefficients: YCbCrCoefficients,
        range: YCbCrRange,
        siting: ChromaSiting,
    ) -> Self {
        let bit_depth = format.bit_depth();
        let (matrix, offsets) = ycbcr_to_rgb(coefficients, range, bit_depth);
        let max = ((1u32 << bit_depth) - 1) as f32;
        let fixed = |value: f32| (value * FIXED_ONE).round() as i32;

        Self {
            format,
            siting,
            luma_offset: (offsets[0] * max).round() as i32,
            chroma_offset: (offsets[1] * max).round() as i32,
            luma_gain: fixed(matrix[0][0]),
            red_from_cr: fixed(matrix[0][2]),
            green_from_cb: fixed(matrix[1][1]),
            green_from_cr: fixed(matrix[1][2]),
            blue_from_cb: fixed(matrix[2][1]),
            luma: Vec::new(),
            chroma: Default::default(),
            upper: Default::default(),
            full: Default::default(),
            columns: Vec::new(),
        }
    }

    /// Rows of `plane` a decode of luma `rows` reads, for an image `height` tall.
    pub fn source_rows(
        &self,
        format: YuvFormat,
        plane: usize,
        rows: Range<usize>,
        height: usize,
    ) -> Range<usize> {
        if format != self.format
            || rows.is_empty()
            || rows.end > height
            || plane >= format.plane_count()
            || (format.halves_rows() && !height.is_multiple_of(2))
        {
            return 0..0;
        }

        if plane == 0 || !format.halves_rows() {
            return rows;
        }

        let count = height / 2;
        let first = self.siting.vertical(rows.start, count).low;
        let last = self.siting.vertical(rows.end - 1, count).high;

        first..last + 1
    }

    /// Decodes luma `rows` of `image` into `out`, `width` pixels per row, rows
    /// consecutive. Pixels are little-endian DRM words: XRGB8888 for 8-bit
    /// formats, XRGB2101010 with alpha bits set for 10-bit ones.
    /// On failure no destination pixels are changed.
    pub fn decode(
        &mut self,
        image: &YuvImage<'_>,
        rows: Range<usize>,
        out: &mut [[u8; 4]],
    ) -> DecodeStatus {
        if image.format != self.format {
            return DecodeStatus::FormatMismatch;
        }

        if image.width == 0
            || image.height == 0
            || !image.width.is_multiple_of(2)
            || (image.format.halves_rows() && !image.height.is_multiple_of(2))
            || image.width.checked_mul(2).is_none()
        {
            return DecodeStatus::InvalidSize;
        }

        if rows.start > rows.end || rows.end > image.height {
            return DecodeStatus::InvalidRows;
        }
        if rows.len() > out.len() / image.width {
            return DecodeStatus::ShortOutput;
        }
        if rows.is_empty() {
            return DecodeStatus::Complete;
        }

        for plane in 0..image.format.plane_count() {
            let needed = self.source_rows(image.format, plane, rows.clone(), image.height);
            let stride = image.format.row_bytes(plane, image.width);
            if needed.end > image.planes[plane].len() / stride {
                return DecodeStatus::ShortPlane(plane);
            }
        }

        let width = image.width;
        let ten_bit = image.format.bit_depth() == 10;

        self.prepare(width);

        for (y, out_row) in rows.zip(out.chunks_exact_mut(width)) {
            self.unpack_luma(image, y);
            self.unpack_chroma(image, y);
            self.convert(out_row, ten_bit);
        }
        DecodeStatus::Complete
    }

    fn prepare(&mut self, width: usize) {
        self.luma.resize(width, 0);

        for buffer in self.chroma.iter_mut().chain(&mut self.upper) {
            buffer.resize(width / 2, 0);
        }

        for buffer in &mut self.full {
            buffer.resize(width, 0);
        }

        if self.columns.len() != width {
            self.columns = (0..width)
                .map(|x| self.siting.horizontal(x, width / 2))
                .collect();
        }
    }

    fn unpack_luma(&mut self, image: &YuvImage<'_>, y: usize) {
        let row = image.row(0, y);

        match image.format {
            YuvFormat::Nv12 | YuvFormat::Yuv420 => {
                for (sample, &byte) in self.luma.iter_mut().zip(row) {
                    *sample = i32::from(byte);
                }
            }
            YuvFormat::P010 => {
                for (sample, pair) in self.luma.iter_mut().zip(row.as_chunks::<2>().0) {
                    *sample = i32::from(u16::from_le_bytes(*pair) >> 6);
                }
            }
            YuvFormat::Yuyv => {
                for (sample, pair) in self.luma.iter_mut().zip(row.as_chunks::<2>().0) {
                    *sample = i32::from(pair[0]);
                }
            }
        }
    }

    /// Fills `full` with the chroma of luma row `y` at every column.
    fn unpack_chroma(&mut self, image: &YuvImage<'_>, y: usize) {
        let format = image.format;

        if format.halves_rows() {
            let blend = self.siting.vertical(y, image.height / 2);
            Self::unpack_chroma_row(image, blend.low, &mut self.chroma);

            if blend.high_weight != 0 && blend.high != blend.low {
                Self::unpack_chroma_row(image, blend.high, &mut self.upper);
                let weight = blend.high_weight as i32;

                for (mixed, upper) in self.chroma.iter_mut().zip(&self.upper) {
                    for (sample, &above) in mixed.iter_mut().zip(upper) {
                        *sample = (*sample * (8 - weight) + above * weight + 4) >> 3;
                    }
                }
            }
        } else {
            Self::unpack_chroma_row(image, y, &mut self.chroma);
        }

        for (full, half) in self.full.iter_mut().zip(&self.chroma) {
            for (sample, blend) in full.iter_mut().zip(&self.columns) {
                let weight = blend.high_weight as i32;

                *sample = (half[blend.low] * (8 - weight) + half[blend.high] * weight + 4) >> 3;
            }
        }
    }

    /// Reads chroma row `row` of the image at half luma width into `target`.
    fn unpack_chroma_row(image: &YuvImage<'_>, row: usize, target: &mut [Vec<i32>; 2]) {
        let [cb, cr] = target;

        match image.format {
            YuvFormat::Nv12 => {
                let pairs = image.row(1, row).as_chunks::<2>().0;

                for ((cb, cr), pair) in cb.iter_mut().zip(cr.iter_mut()).zip(pairs) {
                    *cb = i32::from(pair[0]);
                    *cr = i32::from(pair[1]);
                }
            }
            YuvFormat::P010 => {
                let samples = image.row(1, row).as_chunks::<4>().0;

                for ((cb, cr), quad) in cb.iter_mut().zip(cr.iter_mut()).zip(samples) {
                    *cb = i32::from(u16::from_le_bytes([quad[0], quad[1]]) >> 6);
                    *cr = i32::from(u16::from_le_bytes([quad[2], quad[3]]) >> 6);
                }
            }
            YuvFormat::Yuyv => {
                let quads = image.row(0, row).as_chunks::<4>().0;

                for ((cb, cr), quad) in cb.iter_mut().zip(cr.iter_mut()).zip(quads) {
                    *cb = i32::from(quad[1]);
                    *cr = i32::from(quad[3]);
                }
            }
            YuvFormat::Yuv420 => {
                for (plane, target) in [(1, cb), (2, cr)] {
                    for (sample, &byte) in target.iter_mut().zip(image.row(plane, row)) {
                        *sample = i32::from(byte);
                    }
                }
            }
        }
    }

    /// Matrix multiply, clamp and pack one row; plain i32 math over slices.
    fn convert(&self, out: &mut [[u8; 4]], ten_bit: bool) {
        let (max, shifts, alpha) = if ten_bit {
            (1023, [20, 10, 0], 0xC000_0000u32)
        } else {
            (255, [16, 8, 0], 0xFF00_0000u32)
        };

        let rows = self.luma.iter().zip(&self.full[0]).zip(&self.full[1]);

        for (pixel, ((&y, &cb), &cr)) in out.iter_mut().zip(rows) {
            let luma = (y - self.luma_offset) * self.luma_gain + ROUNDING;
            let cb = cb - self.chroma_offset;
            let cr = cr - self.chroma_offset;

            let red = (luma + self.red_from_cr * cr) >> FIXED_SHIFT;
            let green = (luma + self.green_from_cb * cb + self.green_from_cr * cr) >> FIXED_SHIFT;
            let blue = (luma + self.blue_from_cb * cb) >> FIXED_SHIFT;

            let word = alpha
                | (red.clamp(0, max) as u32) << shifts[0]
                | (green.clamp(0, max) as u32) << shifts[1]
                | (blue.clamp(0, max) as u32) << shifts[2];

            *pixel = word.to_le_bytes();
        }
    }
}

/// Outcome of decoding a complete range of rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeStatus {
    Complete,
    InvalidSize,
    InvalidRows,
    FormatMismatch,
    ShortPlane(usize),
    ShortOutput,
}

#[test]
fn rejects_bad_input_before_writing_any_pixels() {
    let mut decoder = YuvDecoder::new(
        YuvFormat::Yuyv,
        YCbCrCoefficients::Bt709,
        YCbCrRange::Limited,
        ChromaSiting::default(),
    );
    let mut out = [[17; 4]; 2];
    let packed = |w, h| YuvImage::new(YuvFormat::Yuyv, w, h, [&[125, 128, 125, 128], &[], &[]]);
    for (w, h) in [(0, 2), (2, 0), (1, 1)] {
        assert_eq!(
            decoder.decode(&packed(w, h), 0..1, &mut out),
            DecodeStatus::InvalidSize
        );
    }

    let nv12 = YuvImage::new(YuvFormat::Nv12, 2, 2, [&[0; 4], &[0; 2], &[]]);
    assert_eq!(
        decoder.decode(&nv12, 0..1, &mut out),
        DecodeStatus::FormatMismatch
    );
    assert_eq!(
        decoder.decode(&packed(2, 1), 0..2, &mut out),
        DecodeStatus::InvalidRows
    );
    assert_eq!(
        decoder.decode(&packed(2, 2), 0..2, &mut out),
        DecodeStatus::ShortOutput
    );
    assert_eq!(
        decoder.decode(&packed(2, 2), 1..2, &mut out),
        DecodeStatus::ShortPlane(0)
    );
    assert_eq!(out, [[17; 4]; 2]);
    assert_eq!(
        decoder.decode(&packed(2, 1), 0..1, &mut out),
        DecodeStatus::Complete
    );
    assert_eq!(out, [[127, 127, 127, 255]; 2]);
}
