//! Unified 10-bpc Gamma 2.2 HDR compositing pass (`VK_FORMAT_A2B10G10R10_UNORM_PACK32`):
//! state owned by `OutputStage`, `Uploads` entrypoints (`set_hdr_scene`, `hdr_layer`,
//! `hdr_scene`), and configuration structs for scanout and post-capture overlays.
use stilra_sys_vulkan_resources::hdr_params::validate_params;
pub mod encode;

use super::blur::begin;
use super::canvas::{Area, Canvas, Paint};
use super::ffi::*;
use super::layers::{EffectImage, Kind};
use super::output_stage::{OutputStage, before};
use super::upload::Uploads;
use crate::shaders;
use std::io::Result;

pub use stilra_sys_vulkan_api::vk::HdrSceneParams;
pub use stilra_sys_vulkan_effects::hdr_draw::ColorQuad;

/// Display-only draws applied after captures copy the clean HDR scene and PQ codes.
/// Callers damage these rectangles on the next frame so the persistent scene repaints them.
#[derive(Default)]
pub struct HdrPostCapture<'a> {
    /// Premultiplied Gamma 2.2 `H` fills blended over the scene (e.g. a lock/idle veil).
    pub shade: &'a [(Area, [f32; 4])],
    /// SDR textures blitted over the scene (e.g. a software pointer): `(id, viewport, clip)`.
    pub sprites: &'a [(u32, Area, Area)],
    /// Solid ten-bit PQ-encoded rectangles overwritten onto the PQ output (e.g. share rings).
    pub overlay: &'a [(Area, [f32; 4])],
}

impl HdrPostCapture<'_> {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.shade.is_empty() && self.sprites.is_empty() && self.overlay.is_empty()
    }

    /// The clips drawn into the scene, which its codes must be encoded again under.
    #[inline]
    pub fn reencoded(&self) -> impl Iterator<Item = Area> {
        let shade = self.shade.iter().map(|&(clip, _)| clip);
        shade.chain(self.sprites.iter().map(|&(_, _, clip)| clip))
    }
}

/// Parameters for [`Paint::submit_hdr_scene`].
pub struct HdrSceneSubmit<'a> {
    /// Optional 3D ICC cube texture id (`Uploads::color_cube`); when `Some`, encodes
    /// directly from Gamma 2.2 `H` via `ICC_HDR` instead of `ENCODE_HDR`.
    pub icc: Option<u32>,
    /// Optional `hdr_scene` (Gamma 2.2 `peak_comp`) → SDR (`W_out`) color transform
    /// used only when SDR capture (`CapturePlanes::Scene` / `SceneAndPq`) is active.
    pub sdr_capture: Option<&'a shaders::Color>,
    /// Display-only veil, software pointer and PQ indicator draws applied after capture.
    pub post_capture: HdrPostCapture<'a>,
    /// Apply inverse-paired blue-noise dither (`1.0 - threshold`) during PQ encode.
    pub dither: bool,
}

impl Default for HdrSceneSubmit<'_> {
    #[inline]
    fn default() -> Self {
        Self {
            icc: None,
            sdr_capture: None,
            post_capture: HdrPostCapture::default(),
            dither: true,
        }
    }
}

/// `Uploads` methods of this module.
pub trait UploadsHdrScene<'a> {
    /// Ends the upload phase and begins the unified 10-bpc Gamma 2.2 HDR scene pass.
    fn hdr_scene(self, params: HdrSceneParams) -> Result<Paint<'a>>;
}

impl<'a> UploadsHdrScene<'a> for Uploads<'a> {
    #[inline]
    fn hdr_scene(self, params: HdrSceneParams) -> Result<Paint<'a>> {
        validate_params(params)?;
        self.canvas.hdr_params = Some(params);
        self.canvas.begin_hdr_scene(params)
    }
}

/// `Paint` methods of this module.
pub trait PaintHdrScene {}

impl PaintHdrScene for Paint<'_> {}

/// `Canvas` methods of this module.
pub trait CanvasHdrScene {
    fn begin_hdr_scene(&mut self, params: HdrSceneParams) -> Result<Paint<'_>>;
}

impl CanvasHdrScene for Canvas {
    fn begin_hdr_scene(&mut self, params: HdrSceneParams) -> Result<Paint<'_>> {
        if self.chain.is_empty()
            && let Some(dropped) = self.target.take()
            && let Some(hdr) = &mut self.hdr
        {
            hdr.forget_view(dropped.view());
        }

        self.sdr = None;

        let graphics = self.graphics.clone();
        let extent = self.extent;
        if self.hdr.is_none() {
            self.hdr = Some(OutputStage::new_scene(self)?);
        }

        let pass = graphics.hdr_scene_pass()?;
        let command = self.slot.command();
        let framebuffer = {
            let stage = self.hdr.as_mut().expect("created above");
            if stage.scene.hdr_scene.is_none() {
                stage.scene.hdr_scene = Some(EffectImage::new(
                    graphics,
                    Kind::HdrScene,
                    extent.width,
                    extent.height,
                )?);
            }

            let scene = stage.scene.hdr_scene.as_ref().expect("created above");
            // SAFETY: `command` is this canvas's recording buffer, outside a render pass.
            unsafe {
                scene.barrier(command, before(stage.scene.hdr_scene_written));
            };
            scene.storage.framebuffer()
        };

        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };
        // SAFETY: the pass and framebuffer are this canvas's own; no pass is open.
        unsafe { begin(self, pass, framebuffer, render_area) };
        self.hdr_scene_pass = true;
        let origin = self.origin;
        Ok(Paint::new_hdr(self, origin, extent, params))
    }
}

#[cfg(test)]
mod tests;
