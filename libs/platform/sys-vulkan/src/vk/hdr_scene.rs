//! Unified 10-bpc Gamma 2.2 HDR compositing pass (`VK_FORMAT_A2B10G10R10_UNORM_PACK32`):
//! state owned by `OutputStage`, `Uploads` entrypoints (`set_hdr_scene`, `hdr_layer`,
//! `hdr_scene`), and configuration structs for scanout and post-capture overlays.
mod blur;
mod draw;
mod encode;

use super::blur::{Layer, begin};
use super::canvas::{Area, Canvas, Paint};
use super::ffi::*;
use super::layers::{EffectImage, Kind};
use super::output_stage::{OutputStage, before};
use super::upload::Uploads;
use crate::shaders;
use std::io::{Error, ErrorKind, Result};
use std::ptr::null_mut;

pub use draw::ColorQuad;
pub use stilra_sys_vulkan_api::vk::HdrSceneParams;

/// Persistent unified HDR scene image and lazy SDR capture target owned by `OutputStage`.
#[derive(Default)]
pub(super) struct HdrSceneState {
    pub(super) hdr_scene: Option<EffectImage>,
    pub(super) hdr_scene_written: bool,
    pub(super) sdr_capture: Option<EffectImage>,
    pub(super) sdr_capture_written: bool,
}

impl HdrSceneState {
    pub(super) fn image_bytes(&self) -> usize {
        self.hdr_scene.as_ref().map_or(0, EffectImage::bytes)
            + self.sdr_capture.as_ref().map_or(0, EffectImage::bytes)
    }

    pub(super) fn release_sdr_capture(&mut self) {
        self.sdr_capture = None;
        self.sdr_capture_written = false;
    }
}

impl OutputStage {
    /// Creates an output stage for the unified HDR scene pass without eagerly
    /// compiling legacy `COLOR` or `DISPLAY` pipelines.
    pub(super) fn new_scene(canvas: &Canvas) -> Result<Self> {
        let graphics = canvas.graphics.clone();
        let Extent2D { width, height } = canvas.extent;
        Ok(Self {
            light: None,
            codes: canvas
                .pq_chain
                .is_empty()
                .then(|| EffectImage::new(graphics.clone(), Kind::Pq, width, height))
                .transpose()?,
            scene: Default::default(),
            graphics,
            frame_sets: Vec::new(),
            frame: null_mut(),
            written: false,
            lit: false,
            idle_light_frames: 0,
        })
    }
}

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
    pub(super) fn is_empty(&self) -> bool {
        self.shade.is_empty() && self.sprites.is_empty() && self.overlay.is_empty()
    }

    /// The clips drawn into the scene, which its codes must be encoded again under.
    pub(super) fn reencoded(&self) -> impl Iterator<Item = Area> {
        let mut clips = Vec::new();
        clips.extend(self.shade.iter().map(|&(clip, _)| clip));
        clips.extend(self.sprites.iter().map(|&(_, _, clip)| clip));
        clips.into_iter()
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
    fn default() -> Self {
        Self {
            icc: None,
            sdr_capture: None,
            post_capture: HdrPostCapture::default(),
            dither: true,
        }
    }
}

fn validate_params(params: HdrSceneParams) -> Result<()> {
    let matrix_finite = params.sdr_to_hdr.iter().flatten().all(|v| v.is_finite());
    if !params.peak_comp.is_finite()
        || params.peak_comp <= 0.0
        || !params.sdr_white_g22.is_finite()
        || params.sdr_white_g22 < 0.0
        || !matrix_finite
    {
        return Err(Error::other("invalid HDR scene parameters"));
    }
    Ok(())
}

pub(super) fn color_quad_opacity(opacity: f32) -> Result<f32> {
    if !opacity.is_finite() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "non-finite color_quad opacity",
        ));
    }
    Ok(opacity.clamp(0.0, 1.0))
}

pub(super) fn hdr_blit_flags(passthrough: bool, opacity: f32) -> u32 {
    let mut flags = if !passthrough && opacity >= 1.0 {
        shaders::HDR_FLAG_DITHER
    } else {
        0
    };

    if passthrough {
        flags |= shaders::HDR_FLAG_PASSTHROUGH;
    }
    flags
}

impl<'a> Uploads<'a> {
    /// Configures whether subsequent `Uploads::layer` allocations during this frame use
    /// `Kind::HdrLayer` (`A2B10G10R10_UNORM` Gamma 2.2 `H`) instead of BGRA8.
    pub fn set_hdr_scene(&mut self, params: Option<HdrSceneParams>) -> Result<()> {
        if let Some(params) = params {
            validate_params(params)?;
        }

        self.canvas.hdr_params = params;
        Ok(())
    }

    /// Begins an offscreen 10-bpc Gamma 2.2 HDR backdrop layer covering output `area`.
    pub fn hdr_layer(&mut self, area: Area, params: HdrSceneParams) -> Result<Layer<'_>> {
        validate_params(params)?;
        self.begin_layer(area, Kind::HdrLayer, Some(params))
    }

    /// Ends the upload phase and begins the unified 10-bpc Gamma 2.2 HDR scene pass.
    pub fn hdr_scene(self, params: HdrSceneParams) -> Result<Paint<'a>> {
        validate_params(params)?;
        self.canvas.hdr_params = Some(params);
        self.canvas.begin_hdr_scene(params)
    }
}

impl Paint<'_> {
    /// Unified Gamma 2.2 HDR scene parameters when painting into `hdr_scene` or `HdrLayer`.
    pub fn hdr_scene_params(&self) -> Option<HdrSceneParams> {
        self.hdr_scene
    }
}

impl Canvas {
    fn begin_hdr_scene(&mut self, params: HdrSceneParams) -> Result<Paint<'_>> {
        if self.chain.is_empty()
            && let Some(dropped) = self.target.take()
            && let Some(hdr) = &mut self.hdr
        {
            hdr.forget_view(dropped.view);
        }

        self.sdr = None;

        let graphics = self.graphics.clone();
        let extent = self.extent;
        if self.hdr.is_none() {
            self.hdr = Some(OutputStage::new_scene(self)?);
        }

        let pass = graphics.hdr_scene_pass()?;
        let command = self.slot.command;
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
            scene.barrier(command, before(stage.scene.hdr_scene_written));
            scene.storage.framebuffer
        };

        let render_area = Rect2D {
            offset: Offset2D::default(),
            extent,
        };
        begin(self, pass, framebuffer, render_area);
        self.hdr_scene_pass = true;
        let origin = self.origin;
        Ok(Paint::new_hdr(self, origin, extent, params))
    }

    pub(super) fn ensure_sdr_pass(&self, op: &str) -> Result<()> {
        if self.hdr_scene_pass {
            return Err(Error::other(format!("{op} cannot use an HDR scene pass")));
        }

        if self.has_hdr_capture_patches() {
            return Err(Error::other(
                "HDR layer capture patch requires submit_hdr_scene",
            ));
        }
        Ok(())
    }

    pub(super) fn commit_hdr_scene(&mut self) {
        if let Some(stage) = &mut self.hdr {
            stage.scene.hdr_scene_written = true;
            stage.scene.sdr_capture_written |= self.hdr_sdr_captured;
        }
    }
}

#[cfg(test)]
mod tests;
