//! The committed image of a surface and the regions its client described.

use super::super::PixelStorage;
use crate::commit::shm_restore;

pub(crate) use wm_surface_model::regions::{InputRegionUpdate, StagedCommit, SurfaceRegions};

/// The committed image: its pixels, where they live and what is known about them.
#[derive(Default)]
pub(crate) struct SurfaceImage {
    /// A buffer was committed at least once.
    pub(crate) committed: bool,
    pub(crate) pixels: PixelStorage,
    pub(crate) upload: UploadState,
    pub(crate) ten_bit: bool,
    pub(crate) hdr: Option<Box<crate::render::hdr_surface::Image>>,
    pub(crate) solid_pixel: Option<[u8; 4]>,
    pub(crate) solid_rows: Vec<Option<[u8; 4]>>,
    pub(crate) w: i32,
    pub(crate) h: i32,
    /// Pixels of a role-less surface, for `wl_pointer.set_cursor`.
    pub(crate) cursor_pixels: Option<crate::commit::cursor_surface::CursorPixels>,
    pub(crate) alpha: bool,
}

/// What the Vulkan texture holds of the image, and what it takes to bring it up to date.
#[derive(Default)]
pub(crate) struct UploadState {
    /// The texture is the only copy of the image: `pixels` is empty until
    /// `State::materialize_pixels` reads it back.
    pub(crate) lazy: bool,
    /// The texture was lost with its device: the next commit copies the whole image.
    pub(crate) lost: bool,
    /// Recovery source for the last shm attachment, independent of buffer release.
    pub(crate) source: Option<shm_restore::Source>,
    /// Texture baseline and the shared payoff of row comparisons.
    pub(crate) rows: wm_buffer::shm::rows::RowHistory,
    /// Monotonic timestamp (ns) of the last completed >=8 MiB mapped SHM CPU read/hash.
    pub(crate) last_large_shm_ns: Option<u64>,
}
