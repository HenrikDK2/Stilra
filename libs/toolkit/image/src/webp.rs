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
        let alpha = self.decoder.has_alpha();
        let mut raw = vec![0; self.decoder.output_buffer_size().ok_or(INVALID)?];
        self.decoder.read_image(&mut raw).map_err(|_| INVALID)?;

        Ok(if alpha {
            crate::orientation::pack::<4>(&raw, self.size, self.orientation)
        } else {
            crate::orientation::pack::<3>(&raw, self.size, self.orientation)
        })
    }
}
