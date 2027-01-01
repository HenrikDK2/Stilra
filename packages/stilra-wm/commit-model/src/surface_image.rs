//! The committed image of a surface and what its texture holds of it.

use crate::{cursor_pixels::CursorPixels, hdr_image, shm_source};
use wm_core_api::pixels::PixelStorage;

/// The committed image: its pixels, where they live and what is known about them.
#[derive(Default)]
pub struct SurfaceImage {
    /// A buffer was committed at least once.
    pub committed: bool,
    pub pixels: PixelStorage,
    pub upload: UploadState,
    pub ten_bit: bool,
    pub hdr: Option<Box<hdr_image::Image>>,
    pub solid_pixel: Option<[u8; 4]>,
    pub solid_rows: Vec<Option<[u8; 4]>>,
    pub w: i32,
    pub h: i32,
    /// Pixels of a role-less surface, for `wl_pointer.set_cursor`.
    pub cursor_pixels: Option<CursorPixels>,
    pub alpha: bool,
}

/// What the Vulkan texture holds of the image, and what it takes to bring it up to date.
#[derive(Default)]
pub struct UploadState {
    /// The texture is the only copy of the image: `pixels` is empty until
    /// `State::materialize_pixels` reads it back.
    pub lazy: bool,
    /// The texture was lost with its device: the next commit copies the whole image.
    pub lost: bool,
    /// Recovery source for the last shm attachment, independent of buffer release.
    pub source: Option<shm_source::Source>,
    /// Texture baseline and the shared payoff of row comparisons.
    pub rows: wm_buffer::shm::rows::RowHistory,
    /// Monotonic timestamp (ns) of the last completed >=8 MiB mapped SHM CPU read/hash.
    pub last_large_shm_ns: Option<u64>,
}
