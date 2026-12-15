//! Render pass and pipelines of the HDR output stage (output_stage.rs).
use super::QuadPipelines;
use super::ffi::*;
use super::texture::VK_IMAGE_LAYOUT_GENERAL;
use crate::shaders;
use std::cell::Cell;
use std::io::Result;
use std::ptr::null;

/// `VK_FORMAT_A2R10G10B10_UNORM_PACK32`: DRM `XRGB2101010` word layout; mandatory
/// for color attachments.
pub(super) const VK_FORMAT_A2R10G10B10_UNORM_PACK32: u32 = 58;

/// One slot for each fixed shader, render pass, layout and blend combination.
#[derive(Clone, Copy)]
pub(super) enum OutputPipeline {
    Color,
    Encode,
    Sdr,
    IccSdr,
    IccPq,
    Display,
    Frosted,
    Shadow,
}

#[derive(Default)]
pub(super) struct HdrPipelines {
    /// Single-subpass GENERAL render pass for the ten-bit PQ image.
    pub(super) pass: Handle,
    /// Two sampled images for SDR transforms, ICC output or a client over blur.
    pub(super) two_set_layout: Handle,
    pub(super) display_layout: Handle,
    pipelines: [Cell<Handle>; 8],
}

impl HdrPipelines {
    /// # Safety
    ///
    /// No pending command may use the handles, and `device` created them.
    pub(super) unsafe fn destroy(&self, device: Handle, functions: &GraphicsFns) {
        // SAFETY: upheld by the caller. Unused slots contain null handles.
        unsafe {
            for pipeline in &self.pipelines {
                (functions.destroy_pipeline)(device, pipeline.get(), null());
            }
            (functions.destroy_layout)(device, self.display_layout, null());
            (functions.destroy_layout)(device, self.two_set_layout, null());
            (functions.destroy_pass)(device, self.pass, null());
        }
    }
}

impl QuadPipelines {
    pub(super) fn create_output_layouts(&mut self) -> Result<()> {
        self.hdr.pass =
            self.render_pass(VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_IMAGE_LAYOUT_GENERAL)?;
        self.hdr.two_set_layout = self.pipeline_layout_sets(&[self.set_layout; 2])?;
        self.hdr.display_layout = self.pipeline_layout_sets(&[self.set_layout; 3])?;
        Ok(())
    }

    /// Only calibrated PQ output samples a second descriptor set for the ICC cube.
    pub(super) fn encode_pipeline(&self, calibrated: bool) -> Result<(Handle, Handle)> {
        let (kind, layout) = if calibrated {
            (OutputPipeline::IccPq, self.hdr.two_set_layout)
        } else {
            (OutputPipeline::Encode, self.layout)
        };

        Ok((self.output_pipeline(kind)?, layout))
    }

    /// Build only the requested effect or correction. Keep each successful build
    /// on the shared device across canvas resizes, target swaps and mode changes.
    pub(super) fn output_pipeline(&self, kind: OutputPipeline) -> Result<Handle> {
        use OutputPipeline::{Color, Display, Encode, Frosted, IccPq, IccSdr, Sdr, Shadow};

        let slot = &self.hdr.pipelines[kind as usize];
        if !slot.get().is_null() {
            return Ok(slot.get());
        }

        let hdr = &self.hdr;
        let (code, pass, layout, blend) = match kind {
            Frosted => (shaders::FROSTED, self.pass, hdr.two_set_layout, true),
            Color => (shaders::COLOR, self.float_pass, self.layout, true),
            Encode => (shaders::ENCODE, hdr.pass, self.layout, false),
            Sdr => (shaders::SDR, self.pass, hdr.two_set_layout, true),
            IccSdr => (shaders::ICC, self.pass, hdr.two_set_layout, true),
            IccPq => (shaders::ICC, hdr.pass, hdr.two_set_layout, true),
            Display => (shaders::DISPLAY, hdr.pass, hdr.display_layout, false),
            Shadow => (shaders::SHADOW, self.layer_pass, self.layout, false),
        };
        let vertex = self.module(shaders::QUAD)?;
        let result = self.module(code).and_then(|fragment| {
            let pipeline = self.build_pipeline(vertex, fragment, pass, layout, blend);
            // SAFETY: creation returned and consumed the module synchronously.
            unsafe { (self.functions.destroy_shader)(self.device.device, fragment, null()) };
            pipeline
        });
        // SAFETY: the module was created above and is no longer in use.
        unsafe { (self.functions.destroy_shader)(self.device.device, vertex, null()) };

        let pipeline = result?;
        slot.set(pipeline);
        Ok(pipeline)
    }
}
