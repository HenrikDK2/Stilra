//! Still WebP container and alpha plane decoding.

use crate::{Error, Image, dimensions};

mod lossless;
mod lossy;

const INVALID: Error = "invalid WebP bitstream";

pub(crate) fn matches(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
}

pub(crate) struct Frame<'a> {
    data: &'a [u8],
    alpha: Option<&'a [u8]>,
    lossless: bool,
    orientation: u8,
    pub(crate) size: (usize, usize),
}

impl<'a> Frame<'a> {
    pub(crate) fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let length = usize::try_from(u32::from_le_bytes(
            bytes
                .get(4..8)
                .ok_or(INVALID)?
                .try_into()
                .map_err(|_| INVALID)?,
        ))
        .map_err(|_| INVALID)?;
        let end = length.checked_add(8).ok_or(INVALID)?;
        let mut chunks = bytes.get(12..end).ok_or(INVALID)?;
        let mut alpha = None;
        let mut image = None;
        let mut canvas = None;
        let mut orientation = None;

        while !chunks.is_empty() {
            let header = chunks.get(..8).ok_or(INVALID)?;
            let length = u32::from_le_bytes(header[4..8].try_into().map_err(|_| INVALID)?) as usize;
            chunks = &chunks[8..];
            let data = chunks.get(..length).ok_or(INVALID)?;
            chunks = chunks
                .get(length.checked_add(length % 2).ok_or(INVALID)?..)
                .ok_or(INVALID)?;

            match &header[..4] {
                b"VP8 " | b"VP8L" if image.is_none() => {
                    image = Some((data, &header[..4] == b"VP8L"));
                }
                b"ALPH" if alpha.is_none() && image.is_none() => alpha = Some(data),
                b"VP8X" if canvas.is_none() && image.is_none() && data.len() == 10 => {
                    if data[0] & 2 != 0 {
                        return Err("animated WebP is unsupported");
                    }

                    canvas = Some((uint24(&data[4..7]) + 1, uint24(&data[7..10]) + 1));
                }
                b"ANIM" | b"ANMF" | b"VP8X" | b"ALPH" | b"VP8 " | b"VP8L" => return Err(INVALID),
                b"EXIF" if orientation.is_none() => {
                    orientation = crate::jpeg::tiff_orientation(data)
                }
                _ => {}
            }
        }

        let (data, lossless) = image.ok_or(INVALID)?;

        let size = if lossless {
            if alpha.is_some() {
                return Err(INVALID);
            }

            lossless::size(data)?
        } else {
            lossy::size(data)?
        };

        dimensions(size.0, size.1)?;

        if canvas.is_some_and(|canvas| canvas != size) {
            return Err(INVALID);
        }

        Ok(Self {
            data,
            alpha,
            lossless,
            size,
            orientation: orientation.unwrap_or(1),
        })
    }

    pub(crate) fn decode(self) -> Result<Image, Error> {
        let (width, height) = self.size;

        let pixels = if self.lossless {
            lossless::decode(&self.data[5..], width, height)?
        } else {
            let alpha = self
                .alpha
                .map(|bytes| decode_alpha(bytes, width, height))
                .transpose()?;
            lossy::decode(self.data, width, height, alpha.as_deref())?
        };

        if self.orientation == 1 {
            return Ok(Image {
                width,
                height,
                pixels,
            });
        }

        let (out_width, out_height) = if self.orientation >= 5 {
            (height, width)
        } else {
            (width, height)
        };
        let mut output = vec![0; pixels.len()];

        for (index, pixel) in pixels.into_iter().enumerate() {
            let dest = crate::orientation::index(
                self.orientation,
                self.size,
                index % width,
                index / width,
                out_width,
            );
            output[dest] = pixel;
        }

        Ok(Image {
            width: out_width,
            height: out_height,
            pixels: output,
        })
    }
}

fn uint24(bytes: &[u8]) -> usize {
    usize::from(bytes[0]) | (usize::from(bytes[1]) << 8) | (usize::from(bytes[2]) << 16)
}

fn decode_alpha(bytes: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let (&header, bytes) = bytes.split_first().ok_or(INVALID)?;

    if header >> 4 > 1 {
        return Err(INVALID);
    }

    let mut alpha = match header & 3 {
        0 if bytes.len() == width * height => bytes.to_vec(),
        1 => lossless::decode(bytes, width, height)?
            .into_iter()
            .map(|pixel| (pixel >> 8) as u8)
            .collect(),
        _ => return Err(INVALID),
    };

    let filter = (header >> 2) & 3;

    if filter != 0 {
        for index in 1..alpha.len() {
            let predictor = if index < width {
                alpha[index - 1]
            } else if index % width == 0 || filter == 2 {
                alpha[index - width]
            } else if filter == 1 {
                alpha[index - 1]
            } else {
                let left = i32::from(alpha[index - 1]);
                let top = i32::from(alpha[index - width]);
                let corner = i32::from(alpha[index - width - 1]);
                (left + top - corner).clamp(0, 255) as u8
            };

            alpha[index] = alpha[index].wrapping_add(predictor);
        }
    }

    Ok(alpha)
}
