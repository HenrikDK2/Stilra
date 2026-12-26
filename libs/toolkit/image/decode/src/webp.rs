//! Still WebP decoding through `image-webp`, plus the EXIF orientation it does not apply.

use crate::{Error, Image, dimensions};
use image_webp::WebPDecoder;
use std::io::Cursor;

const INVALID: Error = "invalid WebP bitstream";
/// Decoded bytes always allowed, whatever the compressed length.
const FREE_DECODED_BYTES: usize = 1 << 20;
/// Upper bound on WebP expansion from compressed file bytes to raw RGB/RGBA bytes.
const MAX_WEBP_EXPANSION: usize = 1024;

pub fn matches(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
}

pub struct Frame<'a> {
    decoder: WebPDecoder<Cursor<&'a [u8]>>,
    orientation: u8,
    bytes_len: usize,
    pub size: (usize, usize),
}

impl<'a> Frame<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        #[cfg(test)]
        PARSES.with(|n| n.set(n.get() + 1));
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
            .map_err(|_| INVALID)?
            .and_then(|exif| crate::jpeg::tiff_orientation(&exif))
            .unwrap_or(1);

        Ok(Self {
            decoder,
            orientation,
            bytes_len: bytes.len(),
            size,
        })
    }

    pub fn display_size(&self) -> (usize, usize) {
        if self.orientation >= 5 {
            (self.size.1, self.size.0)
        } else {
            self.size
        }
    }

    pub fn decode(mut self) -> Result<Image, Error> {
        let alpha = self.decoder.has_alpha();
        let raw_len = self.decoder.output_buffer_size().ok_or(INVALID)?;
        if raw_len > FREE_DECODED_BYTES
            && raw_len > self.bytes_len.saturating_mul(MAX_WEBP_EXPANSION)
        {
            return Err("WebP image larger than its data allows");
        }
        let mut raw = vec![0; raw_len];
        self.decoder.read_image(&mut raw).map_err(|_| INVALID)?;

        Ok(if alpha {
            crate::orientation::pack::<4>(&raw, self.size, self.orientation)
        } else {
            crate::orientation::pack::<3>(&raw, self.size, self.orientation)
        })
    }
}

#[cfg(test)]
thread_local! {pub(super) static PARSES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
