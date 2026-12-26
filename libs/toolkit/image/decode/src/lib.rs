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
pub use jpeg::{Exif, JpegFrame, JpegScale, decode_jpeg, jpeg_metadata};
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
    if webp::matches(bytes) {
        let frame = webp::Frame::parse(bytes)?;
        check_limit(frame.display_size(), max_pixels)?;
        return frame.decode();
    }

    if bytes.starts_with(ico::SIGNATURE) {
        return ico::decode_within(bytes, max_pixels);
    }

    if bytes.starts_with(JPEG_SOI) {
        let jpeg = JpegFrame::parse(bytes)?;
        check_limit(jpeg.size(), max_pixels)?;
        return jpeg.decode(JpegScale::Full, None);
    }

    check_limit(source_size(bytes)?, max_pixels)?;
    decode(bytes)
}

fn check_limit((width, height): (usize, usize), max_pixels: usize) -> Result<(), Error> {
    if dimensions(width, height)? > max_pixels {
        return Err("image exceeds pixel limit");
    }

    Ok(())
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

#[test]
fn bounded_decode_inspects_one_resource() {
    let mut icon = vec![
        0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 32, 0, 48, 0, 0, 0, 22, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0,
        0, 2, 0, 0, 0, 1, 0, 32, 0,
    ];
    icon.resize(62, 0);
    icon.extend([1, 2, 3, 255, 0, 0, 0, 0]);
    let webp = include_bytes!("../../tests/images/webp-lossless.webp");
    for (file, counter) in [
        (icon.as_slice(), &ico::PARSES),
        (webp.as_slice(), &webp::PARSES),
    ] {
        let image = decode(file).unwrap();
        let count = image.pixels.len();
        counter.set(0);
        assert_eq!(decode_within(file, count).unwrap().pixels, image.pixels);
        assert_eq!(counter.get(), 1);
        assert_eq!(
            decode_within(file, count - 1).err(),
            Some("image exceeds pixel limit")
        );
        assert_eq!(counter.get(), 2);
    }
}
