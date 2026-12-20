//! Netpbm decoder for ASCII and binary bitmaps, graymaps and pixmaps (P1–P6).

use crate::{Error, Image, dimensions};

/// Largest sample maximum the format allows.
const MAX_SAMPLE_LIMIT: usize = 65535;
/// Binary samples above this maximum take two big-endian bytes.
const ONE_BYTE_MAX: usize = 255;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Encoding {
    /// Whitespace-separated decimal samples.
    Ascii,
    /// Raw samples after one whitespace byte.
    Binary,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Color {
    Bitmap,
    Gray,
    Rgb,
}

impl Color {
    fn channels(self) -> usize {
        match self {
            Self::Bitmap | Self::Gray => 1,
            Self::Rgb => 3,
        }
    }
}

/// Splits off the next whitespace-delimited token, skipping `#` comments.
fn token<'a>(input: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    loop {
        *input = input.trim_ascii_start();

        if input.first() != Some(&b'#') {
            break;
        }

        let comment_len = input
            .iter()
            .position(|&byte| byte == b'\n' || byte == b'\r')
            .ok_or("unterminated comment")?;
        *input = &input[comment_len..];
    }

    let len = input
        .iter()
        .position(|byte| byte.is_ascii_whitespace() || *byte == b'#')
        .unwrap_or(input.len());
    if len == 0 {
        return Err("missing PNM token");
    }

    let (token, rest) = input.split_at(len);
    *input = rest;

    Ok(token)
}

fn number(input: &mut &[u8]) -> Result<usize, Error> {
    std::str::from_utf8(token(input)?)
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or("invalid PNM number")
}

/// Reader for the raster samples after the header.
struct Samples<'a> {
    input: &'a [u8],
    encoding: Encoding,
    /// Sample value that maps to 255.
    max: usize,
}

impl Samples<'_> {
    /// Reads the next sample, scaled to 0..=255 with rounding.
    #[inline]
    fn read(&mut self) -> Result<u32, Error> {
        let value = match self.encoding {
            Encoding::Ascii => number(&mut self.input)?,
            Encoding::Binary if self.max > ONE_BYTE_MAX => {
                let value = u16::from_be_bytes([self.input[0], self.input[1]]);
                self.input = &self.input[2..];
                usize::from(value)
            }
            Encoding::Binary => {
                let value = self.input[0];
                self.input = &self.input[1..];
                usize::from(value)
            }
        };

        if value > self.max {
            return Err("PNM sample exceeds maximum");
        }

        Ok(((value * 255 + self.max / 2) / self.max) as u32)
    }
}

/// Skips the single separator byte (or CRLF) before a binary raster and
/// checks that the raster is complete.
fn binary_raster(input: &[u8], sample_count: usize, max: usize) -> Result<&[u8], Error> {
    if !input.first().is_some_and(u8::is_ascii_whitespace) {
        return Err("missing PNM separator");
    }

    let required = sample_count * if max > ONE_BYTE_MAX { 2 } else { 1 };
    let raster = if input.starts_with(b"\r\n") && input.len() >= required + 2 {
        &input[2..]
    } else {
        &input[1..]
    };

    if raster.len() < required {
        return Err("short PNM raster");
    }

    Ok(raster)
}

fn format(input: &mut &[u8]) -> Result<(Color, Encoding), Error> {
    Ok(match token(input)? {
        b"P1" => (Color::Bitmap, Encoding::Ascii),
        b"P4" => (Color::Bitmap, Encoding::Binary),
        b"P2" => (Color::Gray, Encoding::Ascii),
        b"P3" => (Color::Rgb, Encoding::Ascii),
        b"P5" => (Color::Gray, Encoding::Binary),
        b"P6" => (Color::Rgb, Encoding::Binary),
        _ => return Err("unsupported image format"),
    })
}

pub(crate) fn size(mut input: &[u8]) -> Result<(usize, usize), Error> {
    format(&mut input)?;

    Ok((number(&mut input)?, number(&mut input)?))
}

/// Decodes a complete PNM file.
pub fn decode(mut input: &[u8]) -> Result<Image, Error> {
    let (color, encoding) = format(&mut input)?;
    let width = number(&mut input)?;
    let height = number(&mut input)?;
    let pixel_count = dimensions(width, height)?;
    if color == Color::Bitmap {
        return bitmap(input, encoding, width, height);
    }
    let max = number(&mut input)?;

    if !(1..=MAX_SAMPLE_LIMIT).contains(&max) {
        return Err("invalid PNM maximum");
    }

    if encoding == Encoding::Binary {
        input = binary_raster(input, pixel_count * color.channels(), max)?;

        if color == Color::Rgb && max == ONE_BYTE_MAX {
            let (rgb_pixels, _) = input[..pixel_count * 3].as_chunks::<3>();
            let pixels = rgb_pixels
                .iter()
                .map(|&[red, green, blue]| u32::from_be_bytes([255, red, green, blue]))
                .collect();

            return Ok(Image {
                width,
                height,
                pixels,
            });
        }
    }

    let mut samples = Samples {
        input,
        encoding,
        max,
    };

    let mut pixels = Vec::new();

    for _ in 0..pixel_count {
        let red = samples.read()?;

        let (green, blue) = match color {
            Color::Gray | Color::Bitmap => (red, red),
            Color::Rgb => (samples.read()?, samples.read()?),
        };

        pixels.push(0xff00_0000 | (red << 16) | (green << 8) | blue);
    }

    Ok(Image {
        width,
        height,
        pixels,
    })
}

/// PBM has no maxval. One means black, and each packed row starts on a byte boundary.
fn bitmap(
    mut input: &[u8],
    encoding: Encoding,
    width: usize,
    height: usize,
) -> Result<Image, Error> {
    let count = width * height;
    let pixel = |black| if black { 0xff00_0000 } else { u32::MAX };
    let pixels = match encoding {
        Encoding::Binary => {
            let stride = width.div_ceil(8);
            let raster = binary_raster(input, stride * height, 1)?;
            let mut pixels = Vec::with_capacity(count);
            for row in raster.chunks_exact(stride).take(height) {
                pixels.extend((0..width).map(|x| pixel(row[x / 8] & (0x80 >> (x % 8)) != 0)));
            }
            pixels
        }
        Encoding::Ascii => {
            if input.len() < count {
                return Err("short PBM raster");
            }
            let mut pixels = Vec::new();
            while pixels.len() < count {
                for bit in token(&mut input)?.iter().take(count - pixels.len()) {
                    match bit {
                        b'0' | b'1' => pixels.push(pixel(*bit == b'1')),
                        _ => return Err("invalid PBM sample"),
                    }
                }
            }
            pixels
        }
    };
    Ok(Image {
        width,
        height,
        pixels,
    })
}
