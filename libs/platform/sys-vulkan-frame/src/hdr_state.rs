use super::layers::{EffectImage, Kind};
use super::upload::Uploads;
use super::{Canvas, HdrSceneParams, Paint};
use std::io::{Error, Result};
use stilra_sys_vulkan_resources::hdr_params::validate_params;

/// Persistent unified HDR scene image and lazy SDR capture target owned by `OutputStage`.
#[derive(Default)]
pub struct HdrSceneState {
    pub hdr_scene: Option<EffectImage>,
    pub hdr_scene_written: bool,
    pub sdr_capture: Option<EffectImage>,
    pub sdr_capture_written: bool,
}

impl HdrSceneState {
    #[inline]
    pub fn image_bytes(&self) -> usize {
        self.hdr_scene.as_ref().map_or(0, EffectImage::bytes)
            + self.sdr_capture.as_ref().map_or(0, EffectImage::bytes)
    }

    #[inline]
    pub fn release_sdr_capture(&mut self) {
        self.sdr_capture = None;
        self.sdr_capture_written = false;
    }
}

impl Canvas {
    /// Whether any queued capture patch is a 10-bit `Kind::HdrLayer` that requires
    /// `HDR_TO_SDR` conversion rather than a raw BGRA8 transfer copy.
    #[inline]
    pub fn has_hdr_capture_patches(&self) -> bool {
        self.capture
            .patches
            .iter()
            .any(|patch| self.effects.get(patch.image).kind == Kind::HdrLayer)
    }
}

impl Canvas {
    pub fn ensure_sdr_pass(&self, op: &str) -> Result<()> {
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

    #[inline]
    pub fn commit_hdr_scene(&mut self) {
        if let Some(stage) = &mut self.hdr {
            stage.scene.hdr_scene_written = true;
            stage.scene.sdr_capture_written |= self.hdr_sdr_captured;
        }
    }
}

impl Uploads<'_> {
    /// Configures whether subsequent `Uploads::layer` allocations during this frame use
    /// `Kind::HdrLayer` (`A2B10G10R10_UNORM` Gamma 2.2 `H`) instead of BGRA8.
    #[inline]
    pub fn set_hdr_scene(&mut self, params: Option<HdrSceneParams>) -> Result<()> {
        if let Some(params) = params {
            validate_params(params)?;
        }

        self.canvas.hdr_params = params;
        Ok(())
    }
}

impl Paint<'_> {
    /// Unified Gamma 2.2 HDR scene parameters when painting into `hdr_scene` or `HdrLayer`.
    #[inline]
    pub fn hdr_scene_params(&self) -> Option<HdrSceneParams> {
        self.hdr_scene
    }
}
