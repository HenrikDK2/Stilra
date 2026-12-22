//! PNG decoding through the `png` crate, streamed row by row into packed pixels.

use crate::{Error, Image, PNG_SIGNATURE, dimensions};
use png::{BitDepth, ColorType, Decoder, Limits, Transformations};

const INVALID: Error = "invalid PNG";
/// Row and chunk buffers only; the pixel plane is allocated here, never by the library.
const LIBRARY_ALLOCATION: usize = 64 << 20;

/// Adam7 passes: first column, first row, column step, row step.
const ADAM7: [[usize; 4]; 7] = [
    [0, 0, 8, 8],
    [4, 0, 8, 8],
    [0, 4, 4, 8],
    [2, 0, 4, 4],
    [0, 2, 2, 4],
    [1, 0, 2, 2],
    [0, 1, 1, 2],
];

/// Bits per pixel from the IHDR chunk of an icon image, without decoding it.
pub(super) fn icon_depth(file: &[u8]) -> Result<u16, Error> {
    let header = file
        .strip_prefix(PNG_SIGNATURE)
        .and_then(|chunks| chunks.get(..8 + 13))
        .ok_or("truncated PNG header")?;

    if header[..4] != 13u32.to_be_bytes() || &header[4..8] != b"IHDR" {
        return Err("missing PNG header");
    }

    let depth = u16::from(header[16]);

    let channels = match header[17] {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        6 => 4,
        _ => return Err("invalid PNG sample format"),
    };

    Ok(channels * depth)
}

/// Reads one sample as 8 bits; 16-bit samples keep their high byte.
fn sample(row: &[u8], index: usize, wide: bool) -> u32 {
    u32::from(row[if wide { index * 2 } else { index }])
}

fn pack(row: &[u8], x: usize, color: ColorType, wide: bool) -> u32 {
    let at = |channel| sample(row, x * channels(color) + channel, wide);

    match color {
        ColorType::Grayscale => u32::from_be_bytes([255, at(0) as u8, at(0) as u8, at(0) as u8]),
        ColorType::GrayscaleAlpha => {
            u32::from_be_bytes([at(1) as u8, at(0) as u8, at(0) as u8, at(0) as u8])
        }
        ColorType::Rgb => u32::from_be_bytes([255, at(0) as u8, at(1) as u8, at(2) as u8]),
        _ => u32::from_be_bytes([at(3) as u8, at(0) as u8, at(1) as u8, at(2) as u8]),
    }
}

fn channels(color: ColorType) -> usize {
    match color {
        ColorType::Grayscale | ColorType::Indexed => 1,
        ColorType::GrayscaleAlpha => 2,
        ColorType::Rgb => 3,
        ColorType::Rgba => 4,
    }
}

/// Writes the pixels of `data` into every `step`th column of `output` from `first` on.
fn unpack_row(
    output: &mut [u32],
    (first, step): (usize, usize),
    data: &[u8],
    color: ColorType,
    wide: bool,
) {
    let adjacent = first == 0 && step == 1 && !wide;

    match color {
        ColorType::Rgba if adjacent => {
            for (pixel, &[r, g, b, a]) in output.iter_mut().zip(data.as_chunks::<4>().0) {
                *pixel = u32::from_be_bytes([a, r, g, b]);
            }
        }
        ColorType::Rgb if adjacent => {
            for (pixel, &[r, g, b]) in output.iter_mut().zip(data.as_chunks::<3>().0) {
                *pixel = u32::from_be_bytes([255, r, g, b]);
            }
        }
        _ => {
            for (x, pixel) in output.iter_mut().skip(first).step_by(step).enumerate() {
                *pixel = pack(data, x, color, wide);
            }
        }
    }
}

/// Decoded raw scanline bytes always allowed, whatever the compressed length.
const FREE_DECODED_BYTES: usize = 1 << 20;
/// Largest theoretical deflate expansion ratio (1032:1).
const MAX_DEFLATE_EXPANSION: usize = 1032;

/// Decodes a complete PNG file.
pub fn decode(file: &[u8]) -> Result<Image, Error> {
    read(file, None)?.ok_or(INVALID)
}

type Rows<'a> = dyn FnMut(usize, &[u32]) -> Result<(), Error> + 'a;

/// Return a full image for Adam7 or when there is no row consumer.
pub(super) fn read(
    file: &[u8],
    mut consume: Option<&mut Rows<'_>>,
) -> Result<Option<Image>, Error> {
    let mut decoder = Decoder::new_with_limits(
        std::io::Cursor::new(file),
        Limits {
            bytes: LIBRARY_ALLOCATION,
        },
    );
    decoder.set_transformations(Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(|_| INVALID)?;
    let (width, height, interlaced, raw_bits_per_pixel) = {
        let info = reader.info();
        (
            info.width as usize,
            info.height as usize,
            info.interlaced,
            usize::from(info.bit_depth as u8) * channels(info.color_type),
        )
    };

    let pixel_count = dimensions(width, height)?;
    let raw_row_bytes = width
        .checked_mul(raw_bits_per_pixel)
        .and_then(|bits| bits.checked_add(7))
        .map(|bits| bits / 8)
        .and_then(|bytes| bytes.checked_add(1))
        .ok_or("unsupported image dimensions")?;
    let raw_bytes = height
        .checked_mul(raw_row_bytes)
        .ok_or("unsupported image dimensions")?;

    if raw_bytes > FREE_DECODED_BYTES && raw_bytes / MAX_DEFLATE_EXPANSION > file.len() {
        return Err("PNG image larger than its data allows");
    }

    let (color, depth) = reader.output_color_type();
    let wide = depth == BitDepth::Sixteen;

    if depth != BitDepth::Eight && !wide || color == ColorType::Indexed {
        return Err("invalid PNG sample format");
    }

    let passes: &[[usize; 4]] = if interlaced { &ADAM7 } else { &[[0, 0, 1, 1]] };
    let mut passes = passes
        .iter()
        .filter(|g| g[0] < width && g[1] < height)
        .map(|&[x, y, dx, dy]| (x, dx, (y..height).step_by(dy)));
    let mut current = passes.next();
    let samples = channels(color) * if wide { 2 } else { 1 };
    let mut pixels = Vec::new();
    let streaming = !interlaced && consume.is_some();

    while let Some(row) = reader.next_row().map_err(|_| INVALID)? {
        let (first, step, rows) = current.as_mut().ok_or(INVALID)?;
        let y = rows.next().ok_or(INVALID)?;
        let data = row.data();
        let columns = (width - *first).div_ceil(*step);

        if data.len() < columns * samples {
            return Err(INVALID);
        }

        let offset = if streaming { 0 } else { y * width };
        if interlaced {
            if pixels.is_empty() {
                pixels.resize(pixel_count, 0);
            }
        } else {
            let needed = offset + width;
            if pixels.len() < needed {
                pixels.resize(needed, 0);
            }
        }

        let output = &mut pixels[offset..][..width];
        unpack_row(output, (*first, *step), data, color, wide);

        if streaming && let Some(consume) = consume.as_mut() {
            consume(y, output)?;
        }
        if rows.len() == 0 {
            current = passes.next();
        }
    }

    if streaming {
        return if current.is_none() {
            Ok(None)
        } else {
            Err(INVALID)
        };
    }
    if pixels.len() != pixel_count {
        return Err(INVALID);
    }

    Ok(Some(Image {
        width,
        height,
        pixels,
    }))
}

impl crate::Png {
    /// Isolate one embedded PNG from surrounding data, checking each chunk's
    /// length and CRC through IEND. The decoder still validates the image.
    pub fn checked_prefix(bytes: &[u8]) -> Option<&[u8]> {
        let mut chunks = bytes.strip_prefix(PNG_SIGNATURE)?;
        if !chunks.starts_with(b"\0\0\0\rIHDR") {
            return None;
        }
        let mut image_data = false;
        loop {
            let size = u32::from_be_bytes(chunks.get(..4)?.try_into().ok()?) as usize;
            let (chunk, rest) = chunks.split_at_checked(size.checked_add(12)?)?;
            let payload = &chunk[4..size + 8];
            if crate::crc::crc32(payload).to_be_bytes() != chunk[size + 8..] {
                return None;
            }
            match &payload[..4] {
                b"IEND" => {
                    return (size == 0 && image_data).then_some(&bytes[..bytes.len() - rest.len()]);
                }
                b"IDAT" => image_data = true,
                _ => {}
            }
            chunks = rest;
        }
    }
}
