//! Drawing into a canvas: textured and rounded quads, fills, backdrop blur, shadows,
//! downscales and the HDR scene's draws.

#![expect(
    unsafe_code,
    reason = "This crate owns the safe wrappers for the Vulkan API."
)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

use canvas::{Canvas, Paint};
use std::io::Result;
use stilra_sys_vulkan_api::vk::{Area, HdrSceneParams};
use stilra_sys_vulkan_device::Format;
use stilra_sys_vulkan_ffi::{constants, ffi};
use stilra_sys_vulkan_frame::readback_state::LayerImage;
use stilra_sys_vulkan_frame::{canvas, dmabuf_frame, upload};
use stilra_sys_vulkan_memory::texture;
use stilra_sys_vulkan_pipelines::{hdr_pipelines, hdr_scene_pipelines, pipelines, shaders};
use stilra_sys_vulkan_resources::hdr_params::{color_quad_opacity, hdr_blit_flags};
use stilra_sys_vulkan_resources::{blur_kernel, layers};
use upload::Uploads;
pub mod blur;
pub mod blur_passes;
pub mod downscale;
pub mod fill;
pub mod hdr_blur;
pub mod hdr_draw;
pub mod hdr_layer;
pub mod quad;
pub mod shadow;

/// Extension traits carrying the canvas methods of this crate.
pub mod prelude {
    pub use crate::blur::frosted::PaintFrosted;
    pub use crate::blur::{CanvasBlur, PaintBlur, UploadsBlur};
    pub use crate::blur_passes::UploadsBlurPasses;
    pub use crate::blur_passes::input::UploadsInput;
    pub use crate::downscale::{CanvasDownscale, UploadsDownscale};
    pub use crate::fill::PaintFill;
    pub use crate::hdr_blur::PaintHdrBlur;
    pub use crate::hdr_draw::PaintHdrDraw;
    pub use crate::hdr_layer::UploadsHdrLayer;
    pub use crate::quad::PaintQuad;
    pub use crate::shadow::UploadsShadow;
}
