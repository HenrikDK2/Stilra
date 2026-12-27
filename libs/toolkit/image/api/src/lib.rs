//! Shared image dimensions, packed pixels and placement modes.
#![forbid(unsafe_code)]

pub mod adler;
mod packed_pixels;
pub use packed_pixels::PackedPixels;

/// Static description of why decoding or rendering failed.
pub type Error = &'static str;

/// Largest accepted pixel count for decoded and rendered images.
pub const MAX_PIXELS: usize = 64 * 1024 * 1024;

pub const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// JPEG start-of-image marker.
pub const JPEG_SOI: &[u8] = &[0xff, 0xd8];

/// Decoded raster, row-major.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Straight alpha, 0xAARRGGBB.
    pub pixels: Vec<u32>,
}

/// Spawns a scoped thread, returning an error instead of panicking when it cannot start.
pub fn spawn_worker<'scope>(
    scope: &'scope std::thread::Scope<'scope, '_>,
    work: Box<dyn FnOnce() + Send + 'scope>,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, ()>> {
    std::thread::Builder::new().spawn_scoped(scope, work)
}

/// Returns the pixel count of a `w` by `h` image if it is non-empty and within `MAX_PIXELS`.
pub fn dimensions(w: usize, h: usize) -> Result<usize, Error> {
    w.checked_mul(h)
        .filter(|&count| count != 0 && count <= MAX_PIXELS)
        .ok_or("unsupported image dimensions")
}

/// How the wallpaper image is placed on the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Scale to cover the output, cropping the overflow evenly.
    Fill,
    /// Scale to fit inside the output, leaving background bars.
    Fit,
    /// Scale each axis independently to the output size.
    Stretch,
    /// Unscaled, centered and cropped to the output.
    Center,
    /// Unscaled, repeated from the top-left corner.
    Tile,
    /// Background color only; no image.
    Solid,
}

impl Mode {
    /// Parse the wallpaper configuration or command-line mode.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "fill" => Some(Self::Fill),
            "fit" => Some(Self::Fit),
            "stretch" => Some(Self::Stretch),
            "center" => Some(Self::Center),
            "tile" => Some(Self::Tile),
            "solid" | "solid_color" => Some(Self::Solid),
            _ => None,
        }
    }
}
