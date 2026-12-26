//! Data exchanged with the compositor, KMS scanout and the surface profiler.

use std::os::fd::OwnedFd;

/// Largest surface texture edge accepted, in pixels.
pub const MAX_TEXTURE_EDGE: u32 = 8192;

/// One exported swapchain image: what `DRM_IOCTL_MODE_ADDFB2` needs.
pub struct ScanoutImage {
    pub fd: OwnedFd,
    pub width: u32,
    pub height: u32,
    /// The modifier the driver picked among the allowed ones.
    pub modifier: u64,
    /// `(offset, pitch)` of each memory plane, first plane first; all in `fd`.
    pub planes: Vec<(u32, u32)>,
}

/// What the commits of one texture reserved since the stats were last taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitStats {
    pub bytes: u64,
    pub rects: u64,
    /// Reservations served by an idle pooled buffer.
    pub pool_hits: u64,
    /// Reservations that allocated a new staging buffer.
    pub pool_misses: u64,
    /// Bytes copied on the GPU straight from pinned client pages, with no staging.
    pub pinned_bytes: u64,
}

/// Y'CbCr to R'G'B' matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum YcbcrModel {
    Bt601,
    Bt709,
    Bt2020,
}

/// Position of chroma samples along one axis, relative to luma samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChromaSite {
    /// On the even luma sample.
    CositedEven,
    /// Halfway between two luma samples.
    Midpoint,
}

/// How the renderer converts a Y'CbCr image to R'G'B' when sampling it.
///
/// ```text
/// use stilra_sys_vulkan_api::vk::{ChromaSite, Ycbcr, YcbcrModel};
///
/// let video = Ycbcr {
///     model: YcbcrModel::Bt709,
///     full_range: false,
///     x_site: ChromaSite::CositedEven,
///     y_site: ChromaSite::Midpoint,
/// };
/// assert_ne!(video, Ycbcr { full_range: true, ..video });
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ycbcr {
    pub model: YcbcrModel,
    /// Full-range samples; otherwise ITU narrow (limited) range.
    pub full_range: bool,
    pub x_site: ChromaSite,
    pub y_site: ChromaSite,
}
