//! Scanline unfiltering and sample-to-pixel conversion.

use super::{ColorType, Error, Header};

/// Filter types of PNG filter method 0.
const FILTER_NONE: u8 = 0;
const FILTER_SUB: u8 = 1;
const FILTER_UP: u8 = 2;
const FILTER_AVERAGE: u8 = 3;
const FILTER_PAETH: u8 = 4;

/// Alpha of an opaque pixel.
const OPAQUE: u32 = 255;

/// PLTE and tRNS payloads, empty when the chunk is absent.
#[derive(Clone, Copy)]
pub(super) struct ColorChunks<'a> {
    /// RGB triples.
    pub(super) palette: &'a [u8],
    /// Alpha per palette entry, or one 16-bit key sample per channel.
    pub(super) transparency: &'a [u8],
}

impl ColorChunks<'_> {
    /// Transparent color key sample for `channel`.
    #[inline]
    fn key(&self, channel: usize) -> u16 {
        u16::from_be_bytes([
            self.transparency[channel * 2],
            self.transparency[channel * 2 + 1],
        ])
    }
}

/// Paeth predictor: whichever neighbor is closest to `left + above - upper_left`.
fn paeth(left: u8, above: u8, upper_left: u8) -> u8 {
    let left = i32::from(left);
    let above = i32::from(above);
    let upper_left = i32::from(upper_left);

    let left_distance = (above - upper_left).abs();
    let above_distance = (left - upper_left).abs();
    let upper_left_distance = (left + above - 2 * upper_left).abs();

    if left_distance <= above_distance && left_distance <= upper_left_distance {
        left as u8
    } else if above_distance <= upper_left_distance {
        above as u8
    } else {
        upper_left as u8
    }
}

/// Reverses `filter` on `line` in place; `stride` is the bytes per pixel.
pub(super) fn unfilter(
    line: &mut [u8],
    previous: &[u8],
    stride: usize,
    filter: u8,
) -> Result<(), Error> {
    let len = line.len();

    match filter {
        FILTER_NONE => (),
        FILTER_SUB => {
            for i in stride..len {
                line[i] = line[i].wrapping_add(line[i - stride]);
            }
        }
        FILTER_UP => {
            for (byte, above) in line.iter_mut().zip(previous) {
                *byte = byte.wrapping_add(*above);
            }
        }
        FILTER_AVERAGE | FILTER_PAETH if len.is_multiple_of(stride) && stride <= 8 => {
            let previous = &previous[..len];
            let paeth = filter == FILTER_PAETH;

            match stride {
                1 => predict_pixels::<1>(line, previous, paeth),
                2 => predict_pixels::<2>(line, previous, paeth),
                3 => predict_pixels::<3>(line, previous, paeth),
                4 => predict_pixels::<4>(line, previous, paeth),
                6 => predict_pixels::<6>(line, previous, paeth),
                8 => predict_pixels::<8>(line, previous, paeth),
                _ => unfilter_bytes(line, previous, stride, paeth),
            }
        }
        FILTER_AVERAGE | FILTER_PAETH => {
            unfilter_bytes(line, &previous[..len], stride, filter == FILTER_PAETH);
        }
        _ => return Err("invalid PNG filter"),
    }

    Ok(())
}

/// Reverses Average or Paeth one whole pixel at a time. Channels of a pixel
/// are independent, so each step updates `N` lanes together.
fn predict_pixels<const N: usize>(line: &mut [u8], previous: &[u8], paeth: bool) {
    let (pixels, _) = line.as_chunks_mut::<N>();
    let (above_pixels, _) = previous.as_chunks::<N>();
    let mut left = [0; N];
    let mut upper_left = [0; N];

    if paeth {
        for (pixel, above) in pixels.iter_mut().zip(above_pixels) {
            for lane in 0..N {
                let predictor = self::paeth(left[lane], above[lane], upper_left[lane]);
                pixel[lane] = pixel[lane].wrapping_add(predictor);
            }

            left = *pixel;
            upper_left = *above;
        }
    } else {
        for (pixel, above) in pixels.iter_mut().zip(above_pixels) {
            for lane in 0..N {
                pixel[lane] = pixel[lane].wrapping_add(left[lane].midpoint(above[lane]));
            }

            left = *pixel;
        }
    }
}

/// Byte-wise Average or Paeth for lines that are not whole pixels.
fn unfilter_bytes(line: &mut [u8], previous: &[u8], stride: usize, paeth: bool) {
    let len = line.len();
    let head = stride.min(len);

    for i in 0..head {
        let predictor = if paeth { previous[i] } else { previous[i] / 2 };
        line[i] = line[i].wrapping_add(predictor);
    }

    for i in head..len {
        let predictor = if paeth {
            self::paeth(line[i - stride], previous[i], previous[i - stride])
        } else {
            line[i - stride].midpoint(previous[i])
        };
        line[i] = line[i].wrapping_add(predictor);
    }
}

/// Packs 8-bit channels into an ARGB pixel.
#[inline]
fn pack(alpha: u32, red: u32, green: u32, blue: u32) -> u32 {
    (alpha << 24) | (red << 16) | (green << 8) | blue
}

impl Header {
    /// Writes one unfiltered row to every `x_step`th pixel of `pixels`.
    pub(super) fn write_row(
        &self,
        pixels: &mut [u32],
        line: &[u8],
        x_step: usize,
        colors: ColorChunks<'_>,
    ) -> Result<(), Error> {
        // Fast path for the most common format: opaque 8-bit RGB, not interlaced.
        let opaque_rgb8 = self.color == ColorType::Rgb && self.depth == 8;

        if opaque_rgb8 && colors.transparency.is_empty() && x_step == 1 {
            for (pixel, &[red, green, blue]) in pixels.iter_mut().zip(line.as_chunks::<3>().0) {
                *pixel = u32::from_be_bytes([255, red, green, blue]);
            }

            return Ok(());
        }

        if self.color == ColorType::Rgba && self.depth == 8 && x_step == 1 {
            for (pixel, &[red, green, blue, alpha]) in
                pixels.iter_mut().zip(line.as_chunks::<4>().0)
            {
                *pixel = u32::from_be_bytes([alpha, red, green, blue]);
            }

            return Ok(());
        }

        for (column, pixel) in pixels.iter_mut().step_by(x_step).enumerate() {
            let first_sample = column * self.channels;
            *pixel = match self.color {
                ColorType::Grayscale | ColorType::GrayscaleAlpha => {
                    self.gray_pixel(line, first_sample, colors)
                }
                ColorType::Indexed => self.indexed_pixel(line, first_sample, colors)?,
                ColorType::Rgb | ColorType::Rgba => self.rgb_pixel(line, first_sample, colors),
            };
        }

        Ok(())
    }

    /// Reads sample `index` of `line` at the header's bit depth.
    #[inline]
    fn sample(&self, line: &[u8], index: usize) -> u16 {
        let depth = self.depth;

        match depth {
            16 => u16::from_be_bytes([line[index * 2], line[index * 2 + 1]]),
            8 => u16::from(line[index]),
            // Sub-byte samples are packed from the most significant bit.
            _ => {
                let byte = line[index * depth / 8];
                let shift = 8 - depth - index * depth % 8;
                u16::from((byte >> shift) & ((1 << depth) - 1))
            }
        }
    }

    /// Scales a sample to 0..=255.
    #[inline]
    fn scale_to_byte(&self, sample: u16) -> u32 {
        if self.depth == 16 {
            u32::from(sample >> 8)
        } else {
            u32::from(sample) * 255 / ((1 << self.depth) - 1)
        }
    }

    /// Pixel of a grayscale sample, with alpha or color-key transparency.
    #[inline]
    fn gray_pixel(&self, line: &[u8], first_sample: usize, colors: ColorChunks<'_>) -> u32 {
        let gray = self.sample(line, first_sample);

        let alpha = if self.color == ColorType::GrayscaleAlpha {
            self.scale_to_byte(self.sample(line, first_sample + 1))
        } else if !colors.transparency.is_empty() && gray == colors.key(0) {
            0
        } else {
            OPAQUE
        };

        let level = self.scale_to_byte(gray);

        pack(alpha, level, level, level)
    }

    /// Pixel of a palette index, with tRNS alpha when present.
    #[inline]
    fn indexed_pixel(
        &self,
        line: &[u8],
        first_sample: usize,
        colors: ColorChunks<'_>,
    ) -> Result<u32, Error> {
        let index = usize::from(self.sample(line, first_sample));

        if index >= colors.palette.len() / 3 {
            return Err("invalid palette index");
        }

        let entry = &colors.palette[index * 3..];
        let alpha = *colors.transparency.get(index).unwrap_or(&255);
        Ok(pack(
            u32::from(alpha),
            u32::from(entry[0]),
            u32::from(entry[1]),
            u32::from(entry[2]),
        ))
    }

    /// Pixel of RGB samples, with alpha or color-key transparency.
    #[inline]
    fn rgb_pixel(&self, line: &[u8], first_sample: usize, colors: ColorChunks<'_>) -> u32 {
        let red = self.sample(line, first_sample);
        let green = self.sample(line, first_sample + 1);
        let blue = self.sample(line, first_sample + 2);

        let alpha = if self.color == ColorType::Rgba {
            self.scale_to_byte(self.sample(line, first_sample + 3))
        } else if !colors.transparency.is_empty()
            && red == colors.key(0)
            && green == colors.key(1)
            && blue == colors.key(2)
        {
            0
        } else {
            OPAQUE
        };

        pack(
            alpha,
            self.scale_to_byte(red),
            self.scale_to_byte(green),
            self.scale_to_byte(blue),
        )
    }
}

#[cfg(test)]
mod tests;
