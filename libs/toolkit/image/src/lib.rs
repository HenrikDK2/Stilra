//! Still image decoding (PNG, JPEG, WebP, PNM), PNG encoding and wallpaper scaling.

#![forbid(unsafe_code)]

mod backdrop_blur;
mod crc;
mod encode;
mod inflate;
mod jpeg;
mod orientation;
mod png;
mod pnm;
mod preview;
mod scale;
pub mod thumbnail;
mod webp;

pub use backdrop_blur::BackdropBlur;
pub use encode::{Level, Png};
pub use jpeg::{Exif, JpegScale, decode_jpeg, jpeg_metadata};
pub use preview::Preview;
pub use scale::{Mode, render, render_with_workers};

#[cfg(feature = "slideshow")]
mod playlist;
#[cfg(feature = "slideshow")]
pub use playlist::Playlist;
#[cfg(feature = "slideshow")]
pub mod transition;

/// Static description of why decoding or rendering failed.
pub type Error = &'static str;

/// Largest accepted pixel count for decoded and rendered images.
const MAX_PIXELS: usize = 64 * 1024 * 1024;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// JPEG start-of-image marker.
const JPEG_SOI: &[u8] = &[0xff, 0xd8];

/// Decoded raster, row-major.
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

/// Decodes a PNG, JPEG, WebP or PNM file, chosen by its leading bytes.
pub fn decode(bytes: &[u8]) -> Result<Image, Error> {
    if let Some(chunks) = bytes.strip_prefix(PNG_SIGNATURE) {
        png::decode(chunks)
    } else if bytes.starts_with(JPEG_SOI) {
        jpeg::decode(bytes)
    } else if webp::matches(bytes) {
        webp::Frame::parse(bytes)?.decode()
    } else {
        pnm::decode(bytes)
    }
}
