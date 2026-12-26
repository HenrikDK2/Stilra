//! Still image decoding, header inspection and aspect-preserving previews.
#![forbid(unsafe_code)]

mod bmp;
mod formats;
mod gif;
mod inflate;
mod jpeg;
mod metadata;
mod orientation;
mod preview;
mod tiff;

pub mod ico;
pub mod png;
pub mod pnm;
pub mod webp;

pub use formats::{FORMATS, supported_path};
pub use jpeg::{Exif, JpegScale, decode_jpeg, jpeg_metadata};
pub use jpeg::{decode_oriented, frame_size};
pub use metadata::ImageMetadata;
pub use preview::Preview;
pub use stilra_image_api::{Error, Image};
use stilra_image_api::{JPEG_SOI, Mode, PNG_SIGNATURE, dimensions};
use stilra_image_render::render_with_workers;

/// Decodes a PNG, JPEG, GIF, BMP, ICO, WebP, TIFF or PNM file, chosen by its leading bytes.
pub fn decode(bytes: &[u8]) -> Result<Image, Error> {
    let _decode = stilra_trace::profile::span!("decode", [bytes.len() as u64, 0, 0, 0]);

    if bytes.starts_with(PNG_SIGNATURE) {
        png::decode(bytes)
    } else if bytes.starts_with(JPEG_SOI) {
        jpeg::decode(bytes)
    } else if gif::matches(bytes) {
        gif::decode(bytes)
    } else if bytes.starts_with(b"BM") {
        bmp::decode(bytes)
    } else if bytes.starts_with(ico::SIGNATURE) {
        ico::decode(bytes)
    } else if webp::matches(bytes) {
        webp::Frame::parse(bytes)?.decode()
    } else if tiff::is_tiff(bytes) {
        tiff::decode(bytes)
    } else {
        pnm::decode(bytes)
    }
}

/// Like [`decode`], but rejects sources whose header declares more than `max_pixels` before
/// allocating. For files from accounts that are not yet trusted.
pub fn decode_within(bytes: &[u8], max_pixels: usize) -> Result<Image, Error> {
    let (width, height) = if webp::matches(bytes) {
        webp::Frame::parse(bytes)?.display_size()
    } else {
        source_size(bytes)?
    };

    if dimensions(width, height)? > max_pixels {
        return Err("image exceeds pixel limit");
    }

    decode(bytes)
}

pub fn source_size(bytes: &[u8]) -> Result<(usize, usize), Error> {
    if bytes.starts_with(JPEG_SOI) {
        jpeg::frame_size(bytes)
    } else if bytes.starts_with(PNG_SIGNATURE) {
        preview::png_size(bytes)
    } else if gif::matches(bytes) {
        gif::size(bytes)
    } else if bytes.starts_with(b"BM") {
        bmp::size(bytes)
    } else if bytes.starts_with(ico::SIGNATURE) {
        ico::size(bytes)
    } else if tiff::is_tiff(bytes) {
        tiff::size(bytes)
    } else {
        pnm::size(bytes)
    }
}
