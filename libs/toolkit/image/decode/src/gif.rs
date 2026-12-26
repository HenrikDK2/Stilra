use crate::{Error, Image, dimensions};

pub(super) fn matches(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

pub(super) fn size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    let header = bytes.get(6..10).ok_or("truncated GIF header")?;
    Ok((word(header), word(&header[2..])))
}

fn word(bytes: &[u8]) -> usize {
    u16::from_le_bytes([bytes[0], bytes[1]]) as usize
}

fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Result<&'a [u8], Error> {
    let (head, tail) = bytes.split_at_checked(count).ok_or("truncated GIF")?;
    *bytes = tail;

    Ok(head)
}

fn block<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], Error> {
    let count = take(bytes, 1)?[0] as usize;
    take(bytes, count)
}

fn palette<'a>(bytes: &mut &'a [u8], flags: u8) -> Result<&'a [u8], Error> {
    take(
        bytes,
        if flags & 0x80 == 0 {
            0
        } else {
            6 << (flags & 7)
        },
    )
}

fn color(table: &[u8], index: u8) -> Option<u32> {
    let offset = usize::from(index) * 3;
    let rgb = table.get(offset..offset + 3)?;

    Some(u32::from_be_bytes([255, rgb[0], rgb[1], rgb[2]]))
}

fn first_frame(bytes: &mut &[u8]) -> Result<Option<u8>, Error> {
    let mut transparent = None;

    loop {
        match take(bytes, 1)?[0] {
            0x2c => return Ok(transparent),
            0x21 => match take(bytes, 1)?[0] {
                0xf9 => {
                    let extension = block(bytes)?;

                    if extension.len() != 4 || !block(bytes)?.is_empty() {
                        return Err("invalid GIF graphics control");
                    }

                    transparent = (extension[0] & 1 != 0).then_some(extension[3]);
                }
                label => {
                    while !block(bytes)?.is_empty() {}

                    // Plain text is a graphic and consumes its pending control block.
                    if label == 0x01 {
                        transparent = None;
                    }
                }
            },
            _ => return Err("missing GIF image"),
        }
    }
}

/// Decoded pixels always allowed, whatever the compressed length.
const FREE_PIXELS: usize = 1 << 20;
/// Largest 12-bit LZW expansion ratio.
const MAX_LZW_EXPANSION: usize = 2731;

pub(super) fn decode(mut bytes: &[u8]) -> Result<Image, Error> {
    let (width, height) = size(bytes)?;
    let count = dimensions(width, height)?;
    let header = take(&mut bytes, 13)?;
    let global = palette(&mut bytes, header[10])?;
    let transparent = first_frame(&mut bytes)?;
    let frame = take(&mut bytes, 9)?;
    let left = word(frame);
    let top = word(&frame[2..]);
    let columns = word(&frame[4..]);
    let rows = word(&frame[6..]);
    let flags = frame[8];

    if columns == 0 || rows == 0 || left + columns > width || top + rows > height {
        return Err("invalid GIF frame bounds");
    }

    let local = palette(&mut bytes, flags)?;
    let table = if local.is_empty() { global } else { local };
    let min_width = take(&mut bytes, 1)?[0];
    let frame_pixels = columns
        .checked_mul(rows)
        .ok_or("unsupported image dimensions")?;

    if (count > FREE_PIXELS && count / MAX_LZW_EXPANSION > bytes.len())
        || (frame_pixels > FREE_PIXELS && frame_pixels / MAX_LZW_EXPANSION > bytes.len())
    {
        return Err("GIF image larger than its data allows");
    }

    let mut lzw = Lzw::new(bytes, min_width)?;

    let resolve = |index: u8| -> Result<u32, Error> {
        if transparent == Some(index) {
            Ok(0)
        } else {
            color(table, index).ok_or("invalid GIF palette index")
        }
    };

    let interlaced = flags & 0x40 != 0;
    let pixels = if !interlaced && left == 0 && top == 0 && columns == width && rows == height {
        let mut pixels = Vec::new();
        for _ in 0..count {
            let index = lzw.next()?.ok_or("short GIF frame")?;
            pixels.push(resolve(index)?);
        }
        pixels
    } else {
        let first = resolve(lzw.next()?.ok_or("short GIF frame")?)?;
        let background = if transparent.is_some() {
            0
        } else {
            color(global, header[11]).unwrap_or(0)
        };
        let mut pixels = vec![background; count];
        let passes: &[(usize, usize)] = if interlaced {
            &[(0, 8), (4, 8), (2, 4), (1, 2)]
        } else {
            &[(0, 1)]
        };
        let mut first = Some(first);

        for &(start, step) in passes {
            for row in (start..rows).step_by(step) {
                let offset = (top + row) * width + left;

                for pixel in &mut pixels[offset..offset + columns] {
                    *pixel = if let Some(first_pixel) = first.take() {
                        first_pixel
                    } else {
                        let index = lzw.next()?.ok_or("short GIF frame")?;
                        resolve(index)?
                    };
                }
            }
        }

        pixels
    };

    if !lzw.spent() && lzw.next()?.is_some() {
        return Err("long GIF frame");
    }

    // Consume the remainder of the image data up to its block terminator.
    while !block(&mut lzw.bytes)?.is_empty() {}

    Ok(Image {
        width,
        height,
        pixels,
    })
}

const DICTIONARY: usize = 4096;

struct Lzw<'a> {
    bytes: &'a [u8],
    current: &'a [u8],
    bits: u32,
    available: u8,
    clear: usize,
    initial_width: u8,
    width: u8,
    next_code: usize,
    previous: Option<usize>,
    prefixes: [u16; DICTIONARY],
    suffixes: [u8; DICTIONARY],
    stack: [u8; DICTIONARY],
    pending: usize,
}

impl<'a> Lzw<'a> {
    fn new(bytes: &'a [u8], min_width: u8) -> Result<Self, Error> {
        if !(2..=8).contains(&min_width) {
            return Err("invalid GIF LZW width");
        }

        let clear = 1 << min_width;

        Ok(Self {
            bytes,
            current: &[],
            bits: 0,
            available: 0,
            clear,
            initial_width: min_width + 1,
            width: min_width + 1,
            next_code: clear + 2,
            previous: None,
            prefixes: [0; DICTIONARY],
            suffixes: [0; DICTIONARY],
            stack: [0; DICTIONARY],
            pending: 0,
        })
    }

    fn code(&mut self) -> Result<usize, Error> {
        while self.available < self.width {
            if self.current.is_empty() {
                self.current = block(&mut self.bytes)?;
            }

            let byte = take(&mut self.current, 1)?[0];
            self.bits |= u32::from(byte) << self.available;
            self.available += 8;
        }

        let code = self.bits & ((1 << self.width) - 1);
        self.bits >>= self.width;
        self.available -= self.width;

        Ok(code as usize)
    }

    /// Whether only padding bits are left. Some encoders write no end code.
    fn spent(&self) -> bool {
        self.pending == 0 && self.current.is_empty() && self.bytes.first() == Some(&0)
    }

    fn next(&mut self) -> Result<Option<u8>, Error> {
        while self.pending == 0 {
            let code = self.code()?;

            if code == self.clear {
                self.width = self.initial_width;
                self.next_code = self.clear + 2;
                self.previous = None;
            } else if code == self.clear + 1 {
                return Ok(None);
            } else {
                self.expand(code)?;
            }
        }

        self.pending -= 1;

        Ok(Some(self.stack[self.pending]))
    }

    fn expand(&mut self, code: usize) -> Result<(), Error> {
        let extra = code == self.next_code;

        let mut prefix = match (extra, self.previous) {
            (true, Some(previous)) => previous,
            _ if code < self.next_code => code,
            _ => return Err("invalid GIF LZW code"),
        };

        // A new code may refer to the previous string plus its own first byte.
        self.pending = usize::from(extra);

        // Each stored link points to a smaller code, bounding the stack depth.
        while prefix >= self.clear {
            self.stack[self.pending] = self.suffixes[prefix];
            self.pending += 1;
            prefix = self.prefixes[prefix] as usize;
        }

        let first = prefix as u8;
        self.stack[self.pending] = first;
        self.pending += 1;

        if extra {
            self.stack[0] = first;
        }

        if let Some(previous) = self.previous
            && self.next_code < DICTIONARY
        {
            self.prefixes[self.next_code] = previous as u16;
            self.suffixes[self.next_code] = first;
            self.next_code += 1;

            if self.next_code == 1 << self.width && self.width < 12 {
                self.width += 1;
            }
        }

        self.previous = Some(code);

        Ok(())
    }
}

#[cfg(test)]
mod tests;
