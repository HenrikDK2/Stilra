use crate::{Error, Image, dimensions};

mod rle;

const RGB: u32 = 0;
const RLE8: u32 = 1;
const RLE4: u32 = 2;
const BITFIELDS: u32 = 3;
const ALPHA_BITFIELDS: u32 = 6;
const FILE_HEADER: usize = 14;

pub(super) fn word(bytes: &[u8], offset: usize) -> Result<u16, Error> {
    let tail = bytes.get(offset..).ok_or("truncated bitmap")?;
    Ok(u16::from_le_bytes(
        tail.first_chunk().copied().ok_or("truncated bitmap")?,
    ))
}

pub(super) fn dword(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let tail = bytes.get(offset..).ok_or("truncated bitmap")?;
    Ok(u32::from_le_bytes(
        tail.first_chunk().copied().ok_or("truncated bitmap")?,
    ))
}

pub(super) fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    let header = Dib::parse(bytes.get(FILE_HEADER..).ok_or("truncated BMP")?, false)?;
    Ok((header.width, header.height))
}

pub(super) fn decode(bytes: &[u8]) -> Result<Image, Error> {
    let offset = (dword(bytes, 10)? as usize)
        .checked_sub(FILE_HEADER)
        .ok_or("invalid BMP offset")?;
    let dib = &bytes[FILE_HEADER..];

    Dib::parse(dib, false)?.decode(dib, Some(offset))
}

pub(super) struct Dib {
    pub width: usize,
    pub height: usize,
    pub depth: u16,
    top_down: bool,
    icon: bool,
    compression: u32,
    palette: [u32; 256],
    colors: usize,
    masks: [u32; 4],
    pixel_offset: usize,
}

impl Dib {
    pub fn parse(bytes: &[u8], icon: bool) -> Result<Self, Error> {
        let length = dword(bytes, 0)? as usize;
        bytes.get(..length).ok_or("truncated DIB header")?;
        let core = length == 12;

        if !matches!(length, 12 | 40 | 52 | 56 | 108 | 124) {
            return Err("unsupported DIB header");
        }

        let (width, height) = if core {
            (i32::from(word(bytes, 4)?), i32::from(word(bytes, 6)?))
        } else {
            (dword(bytes, 4)? as i32, dword(bytes, 8)? as i32)
        };
        let top_down = height < 0;
        let width = usize::try_from(width).map_err(|_| "invalid BMP width")?;
        let mut height = height.unsigned_abs() as usize;

        if icon {
            if top_down || !height.is_multiple_of(2) {
                return Err("invalid ICO bitmap height");
            }

            height /= 2;
        }

        dimensions(width, height)?;
        let planes = if core { 8 } else { 12 };
        let depth = word(bytes, planes + 2)?;
        let compression = if core { RGB } else { dword(bytes, 16)? };

        if word(bytes, planes)? != 1
            || !matches!(
                (compression, depth),
                (RGB, 1 | 4 | 8 | 16 | 24 | 32)
                    | (RLE8, 8)
                    | (RLE4, 4)
                    | (BITFIELDS | ALPHA_BITFIELDS, 16 | 32)
            )
            || ((top_down || icon) && matches!(compression, RLE4 | RLE8))
        {
            return Err("unsupported BMP encoding");
        }

        let (masks, palette_offset) = channel_masks(bytes, length, compression, depth)?;
        let declared = if core { 0 } else { dword(bytes, 32)? as usize };
        let maximum = if depth <= 8 { 1 << depth } else { 0 };
        let colors = if declared == 0 { maximum } else { declared };

        if maximum != 0 && colors > maximum {
            return Err("invalid BMP palette size");
        }

        let entry_size = if core { 3 } else { 4 };
        let pixel_offset = colors
            .checked_mul(entry_size)
            .and_then(|length| palette_offset.checked_add(length))
            .ok_or("invalid BMP palette size")?;
        let entries = bytes
            .get(palette_offset..pixel_offset)
            .ok_or("truncated BMP palette")?;
        let mut palette = [0; 256];

        if maximum != 0 {
            for (color, bgr) in palette.iter_mut().zip(entries.chunks_exact(entry_size)) {
                *color = u32::from_be_bytes([255, bgr[2], bgr[1], bgr[0]]);
            }
        }

        Ok(Self {
            width,
            height,
            depth,
            top_down,
            icon,
            compression,
            palette,
            colors,
            masks,
            pixel_offset,
        })
    }

    pub fn decode(&self, bytes: &[u8], offset: Option<usize>) -> Result<Image, Error> {
        let offset = offset.unwrap_or(self.pixel_offset);
        let data = bytes
            .get(offset..)
            .filter(|_| offset >= self.pixel_offset)
            .ok_or("invalid BMP pixel offset")?;
        let pixels = if matches!(self.compression, RLE4 | RLE8) {
            self.decode_rle(data)?
        } else {
            self.decode_rows(data)?
        };

        Ok(Image {
            width: self.width,
            height: self.height,
            pixels,
        })
    }

    fn decode_rows(&self, data: &[u8]) -> Result<Vec<u32>, Error> {
        let stride = stride(self.width, self.depth);
        let (rows, mask) = data
            .split_at_checked(stride * self.height)
            .ok_or("truncated BMP rows")?;
        let mut pixels = Vec::with_capacity(self.width * self.height);
        let implicit_alpha = self.icon && self.depth == 32 && self.compression == RGB;

        for y in 0..self.height {
            let row = if self.top_down {
                y
            } else {
                self.height - 1 - y
            };
            let line = &rows[row * stride..][..stride];

            for x in 0..self.width {
                pixels.push(self.pixel(line, x, implicit_alpha)?);
            }
        }

        if self.icon
            && self.masks[3] == 0
            && !(implicit_alpha && pixels.iter().any(|pixel| pixel >> 24 != 0))
        {
            self.apply_mask(mask, &mut pixels, implicit_alpha)?;
        }

        Ok(pixels)
    }

    fn pixel(&self, line: &[u8], x: usize, implicit_alpha: bool) -> Result<u32, Error> {
        let pixel = match self.depth {
            1 => self.index((line[x / 8] >> (7 - x % 8)) & 1)?,
            4 => self.index(nibble(line[x / 2], x))?,
            8 => self.index(line[x])?,
            16 => masked(u32::from(word(line, x * 2)?), self.masks),
            24 => {
                let offset = x * 3;
                u32::from_be_bytes([255, line[offset + 2], line[offset + 1], line[offset]])
            }
            32 => {
                let value = dword(line, x * 4)?;

                match self.compression {
                    RGB if implicit_alpha => value,
                    RGB => value | 0xff00_0000,
                    _ => masked(value, self.masks),
                }
            }
            _ => return Err("unsupported BMP depth"),
        };

        Ok(pixel)
    }

    fn index(&self, index: u8) -> Result<u32, Error> {
        let index = usize::from(index);
        (index < self.colors)
            .then_some(self.palette[index])
            .ok_or("invalid BMP palette index")
    }

    fn apply_mask(&self, mask: &[u8], pixels: &mut [u32], optional: bool) -> Result<(), Error> {
        let stride = stride(self.width, 1);

        let mask = if mask.is_empty() && optional {
            None
        } else {
            Some(
                mask.get(..stride * self.height)
                    .ok_or("truncated ICO mask")?,
            )
        };

        for (y, row) in pixels.chunks_exact_mut(self.width).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                let offset = (self.height - 1 - y) * stride + x / 8;

                if mask.is_some_and(|mask| mask[offset] & (0x80 >> (x % 8)) != 0) {
                    *pixel = 0;
                } else {
                    *pixel |= 0xff00_0000;
                }
            }
        }

        Ok(())
    }
}

fn stride(width: usize, depth: u16) -> usize {
    (width * usize::from(depth)).div_ceil(32) * 4
}

fn nibble(byte: u8, x: usize) -> u8 {
    if x.is_multiple_of(2) {
        byte >> 4
    } else {
        byte & 15
    }
}

fn channel_masks(
    bytes: &[u8],
    length: usize,
    compression: u32,
    depth: u16,
) -> Result<([u32; 4], usize), Error> {
    if !matches!(compression, BITFIELDS | ALPHA_BITFIELDS) {
        return Ok(([0x7c00, 0x03e0, 0x001f, 0], length));
    }

    let alpha = length >= 56 || compression == ALPHA_BITFIELDS;
    let mut masks = [0; 4];
    let mut used = 0;

    for (index, mask) in masks.iter_mut().enumerate().take(if alpha { 4 } else { 3 }) {
        *mask = dword(bytes, 40 + index * 4)?;

        if index == 3 && *mask == 0 && compression == BITFIELDS {
            continue;
        }

        if *mask == 0
            || (*mask & used) != 0
            || (*mask >> (depth - 1)) > 1
            || mask.count_ones() != 32 - mask.leading_zeros() - mask.trailing_zeros()
        {
            return Err("invalid BMP channel mask");
        }

        used |= *mask;
    }

    let mask_end = if alpha { 56 } else { 52 };
    Ok((masks, length.max(mask_end)))
}

fn masked(value: u32, [red, green, blue, alpha]: [u32; 4]) -> u32 {
    let channel = |mask: u32| {
        let shift = mask.trailing_zeros();
        let maximum = u64::from(mask >> shift);
        let sample = u64::from((value & mask) >> shift);
        ((sample * 255 + maximum / 2) / maximum) as u8
    };

    let alpha = if alpha == 0 { 255 } else { channel(alpha) };

    u32::from_be_bytes([alpha, channel(red), channel(green), channel(blue)])
}
