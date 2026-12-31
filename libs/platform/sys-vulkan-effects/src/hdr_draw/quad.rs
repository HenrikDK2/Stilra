//! What `PaintHdrDraw` draws: the caller's quad and its resolved form.

use super::*;

/// Parameters for [`Paint::color_quad`]: drawing a color-managed or HDR surface
/// directly into the unified 10-bpc Gamma 2.2 HDR pass.
pub struct ColorQuad<'a> {
    pub viewport: Area,
    pub clip: Area,
    pub color: &'a shaders::Color,
    pub opacity: f32,
    pub opaque: bool,
}

pub struct ResolvedHdrQuad {
    pub(super) id: u32,
    pub(super) set: Handle,
    pub(super) has_ycbcr: bool,
    pub(super) signal_gain: f32,
    pub(super) crop: [i32; 4],
    pub(super) edge_image: [f32; 4],
    pub(super) pipeline: Handle,
    pub(super) layout: Handle,
    pub(super) flags: u32,
}
