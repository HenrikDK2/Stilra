//! Still image decoding, PNG encoding and wallpaper scaling.

#![forbid(unsafe_code)]

mod backdrop_blur;
mod bmp;
mod crc;
mod encode;
mod formats;
mod gif;
mod ico;
mod inflate;
mod jpeg;
mod metadata;
mod orientation;
mod packed_pixels;
mod png;
mod pnm;
mod preview;
mod scale;
pub mod thumbnail;
mod tiff;
mod webp;

pub use backdrop_blur::BackdropBlur;
pub use encode::{Level, Png};
pub use formats::{FORMATS, supported_path};
pub use jpeg::{Exif, JpegScale, decode_jpeg, jpeg_metadata};
pub use metadata::ImageMetadata;
pub use packed_pixels::PackedPixels;
pub use preview::Preview;
pub use scale::{Mode, render, render_with_workers};

#[cfg(feature = "slideshow")]
mod pictures;
#[cfg(feature = "slideshow")]
mod playlist;
#[cfg(feature = "published")]
pub mod published;
#[cfg(feature = "published")]
pub mod shown;
#[cfg(feature = "slideshow")]
pub use pictures::Pictures;
#[cfg(feature = "slideshow")]
pub use playlist::Playlist;
#[cfg(feature = "slideshow")]
pub mod transition;
#[cfg(feature = "slideshow")]
pub mod wallpaper;

/// Static description of why decoding or rendering failed.
pub type Error = &'static str;

/// Largest accepted pixel count for decoded and rendered images.
const MAX_PIXELS: usize = 64 * 1024 * 1024;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// JPEG start-of-image marker.
const JPEG_SOI: &[u8] = &[0xff, 0xd8];

/// Decoded raster, row-major.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Straight alpha, 0xAARRGGBB.
    pub pixels: Vec<u32>,
}

/// Spawns a scoped thread, returning an error instead of panicking when it cannot start.
fn spawn_worker<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    work: Box<dyn FnOnce() + Send + 'scope>,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, ()>> {
    std::thread::Builder::new().spawn_scoped(scope, work)
}

/// Returns the pixel count of a `w` by `h` image if it is non-empty and within `MAX_PIXELS`.
fn dimensions(w: usize, h: usize) -> Result<usize, Error> {
    w.checked_mul(h)
        .filter(|&count| count != 0 && count <= MAX_PIXELS)
        .ok_or("unsupported image dimensions")
}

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

fn source_size(bytes: &[u8]) -> Result<(usize, usize), Error> {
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
