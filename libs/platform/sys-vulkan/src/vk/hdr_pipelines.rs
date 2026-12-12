//! Render pass and pipelines of the HDR output stage (output_stage.rs).
use super::QuadPipelines;
use super::ffi::*;
use super::texture::VK_IMAGE_LAYOUT_GENERAL;
use crate::shaders;
use std::io::Result;
use std::ptr::{null, null_mut};

/// `VK_FORMAT_A2R10G10B10_UNORM_PACK32`: DRM `XRGB2101010` word layout; mandatory
/// for color attachments.
pub(super) const VK_FORMAT_A2R10G10B10_UNORM_PACK32: u32 = 58;

/// Handles start null, so a partially built set destroys cleanly.
pub(in crate::vk) struct HdrPipelines {
    /// Single-subpass `GENERAL` render pass for the ten-bit PQ image.
    pub(super) pass: Handle,
    /// COLOR on the RGBA16F light image (`float_pass`), blending premultiplied light.
    pub(super) color: Handle,
    /// ENCODE on `pass`.
    pub(super) encode: Handle,
    pub(super) sdr: Handle,
    pub(super) sdr_layout: Handle,
    pub(super) icc_sdr: Handle,
    pub(super) icc_pq: Handle,
    /// Three sampled sets (frame, light, sprite) and the COLOR push.
    pub(super) display_layout: Handle,
    /// DISPLAY on `pass`: display-only codes after the capture copy.
    pub(super) display: Handle,
}

impl Default for HdrPipelines {
    fn default() -> Self {
        Self {
            pass: null_mut(),
            color: null_mut(),
            encode: null_mut(),
            sdr: null_mut(),
            sdr_layout: null_mut(),
            icc_sdr: null_mut(),
            icc_pq: null_mut(),
            display_layout: null_mut(),
            display: null_mut(),
        }
    }
}

impl HdrPipelines {
    /// Destroys every handle; null handles are ignored.
    ///
    /// # Safety
    ///
    /// No pending command may use the handles, and `device` created them.
    pub(super) unsafe fn destroy(&self, device: Handle, functions: &GraphicsFns) {
        // SAFETY: upheld by the caller; destroy functions accept null handles.
        unsafe {
            (functions.destroy_pipeline)(device, self.color, null());
            (functions.destroy_pipeline)(device, self.encode, null());
            (functions.destroy_pipeline)(device, self.sdr, null());
            (functions.destroy_pipeline)(device, self.icc_sdr, null());
            (functions.destroy_pipeline)(device, self.icc_pq, null());
            (functions.destroy_pipeline)(device, self.display, null());
            (functions.destroy_layout)(device, self.display_layout, null());
            (functions.destroy_layout)(device, self.sdr_layout, null());
            (functions.destroy_pass)(device, self.pass, null());
        }
    }
}

impl QuadPipelines {
    /// Creates the PQ render pass and the COLOR and ENCODE pipelines.
    pub(super) fn create_hdr_pipelines(&mut self, vertex: Handle) -> Result<()> {
        self.hdr.pass =
            self.render_pass(VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_IMAGE_LAYOUT_GENERAL)?;

        let color = self.module(shaders::COLOR)?;
        let result = self.pipeline(vertex, color, self.float_pass);

        // SAFETY: module creation succeeded; pipeline creation has returned.
        unsafe { (self.functions.destroy_shader)(self.device.device, color, null()) };
        self.hdr.color = result?;

        let encode = self.module(shaders::ENCODE)?;
        // ENCODE always writes opaque codes. COLOR still blends native surfaces.
        let result = self.build_pipeline(vertex, encode, self.hdr.pass, self.layout, false);

        // SAFETY: as above.
        unsafe { (self.functions.destroy_shader)(self.device.device, encode, null()) };
        self.hdr.encode = result?;

        self.hdr.sdr_layout = self.pipeline_layout_sets(&[self.set_layout, self.set_layout])?;
        let sdr = self.module(shaders::SDR)?;
        let result = self.pipeline_with(vertex, sdr, self.hdr.sdr_layout);

        // SAFETY: pipeline creation has returned, so the module is no longer needed.
        unsafe { (self.functions.destroy_shader)(self.device.device, sdr, null()) };
        self.hdr.sdr = result?;

        let icc = self.module(shaders::ICC)?;
        let layout = self.hdr.sdr_layout;
        let sdr = self.pipeline_with(vertex, icc, layout);
        let pq = self.build_pipeline(vertex, icc, self.hdr.pass, layout, true);

        // SAFETY: both pipeline creation calls have returned.
        unsafe { (self.functions.destroy_shader)(self.device.device, icc, null()) };
        // Store both results before returning any error so Drop owns them.
        self.hdr.icc_sdr = sdr.as_ref().copied().unwrap_or(null_mut());
        self.hdr.icc_pq = pq?;
        sdr?;

        let set = self.set_layout;
        self.hdr.display_layout = self.pipeline_layout_sets(&[set, set, set])?;
        let display = self.module(shaders::DISPLAY)?;
        let layout = self.hdr.display_layout;
        let result = self.build_pipeline(vertex, display, self.hdr.pass, layout, false);

        // SAFETY: pipeline creation has returned.
        unsafe { (self.functions.destroy_shader)(self.device.device, display, null()) };
        self.hdr.display = result?;

        Ok(())
    }
}
