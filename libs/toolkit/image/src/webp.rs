//! Still WebP decoding through `image-webp`, plus the EXIF orientation it does not apply.

use crate::{Error, Image, dimensions};
use image_webp::WebPDecoder;
use std::io::Cursor;

const INVALID: Error = "invalid WebP bitstream";

pub(crate) fn matches(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
}

pub(crate) struct Frame<'a> {
    decoder: WebPDecoder<Cursor<&'a [u8]>>,
    orientation: u8,
    pub(crate) size: (usize, usize),
}

impl<'a> Frame<'a> {
    pub(crate) fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(|_| INVALID)?;
        decoder.set_memory_limit(bytes.len().max(1 << 16));

        if decoder.is_animated() {
            return Err("animated WebP is unsupported");
        }

        let (width, height) = decoder.dimensions();
        let size = (width as usize, height as usize);
        dimensions(size.0, size.1)?;
        let orientation = decoder
            .exif_metadata()
            .ok()
            .flatten()
            .and_then(|exif| crate::jpeg::tiff_orientation(&exif))
            .unwrap_or(1);

        Ok(Self {
            decoder,
            orientation,
            size,
        })
    }

    pub(crate) fn display_size(&self) -> (usize, usize) {
        if self.orientation >= 5 {
            (self.size.1, self.size.0)
        } else {
            self.size
        }
    }

    pub(crate) fn decode(mut self) -> Result<Image, Error> {
        let (width, height) = self.size;
        let alpha = self.decoder.has_alpha();
        let mut raw = vec![0; self.decoder.output_buffer_size().ok_or(INVALID)?];
        self.decoder.read_image(&mut raw).map_err(|_| INVALID)?;

        let channels = if alpha { 4 } else { 3 };
        let pack = |p: &[u8]| {
            let a = if alpha { u32::from(p[3]) } else { 0xff };
            a << 24 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])
        };

        let pixels: Vec<u32> = raw.chunks_exact(channels).map(pack).collect();
        drop(raw);

        if self.orientation == 1 {
            return Ok(Image {
                width,
                height,
                pixels,
            });
        }

        let (out_width, out_height) = self.display_size();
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
