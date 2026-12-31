//! Render pass and pipelines of the HDR output stage (output_stage.rs).
use super::QuadPipelines;
use super::constants::{VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_IMAGE_LAYOUT_GENERAL};
use super::ffi::*;
use crate::shaders;
use std::cell::Cell;
use std::io::Result;
use std::ptr::null;

/// One slot for each fixed shader, render pass, layout and blend combination.
#[derive(Clone, Copy)]
pub enum OutputPipeline {
    Color,
    /// COLOR and ENCODE fused for opaque sources, straight into the code image.
    ColorPq,
    Encode,
    Sdr,
    IccSdr,
    IccPq,
    Display,
    Frosted,
    Shadow,
    /// SHADOW into a ten-bit PQ target (`Uploads::read_pq`).
    ShadowPq,
}

#[derive(Default)]
pub struct HdrPipelines {
    /// Single-subpass GENERAL render pass for the ten-bit PQ image.
    pub(crate) pass: Handle,
    pub(crate) granularity: Extent2D,
    /// Two sampled images for SDR transforms, ICC output or a client over blur.
    pub(crate) two_set_layout: Handle,
    pub(crate) display_layout: Handle,
    pipelines: [Cell<Handle>; 10],
}

impl HdrPipelines {
    /// Single-subpass GENERAL render pass for the ten-bit PQ image.
    #[inline]
    pub fn pass(&self) -> Handle {
        self.pass
    }

    #[inline]
    pub fn granularity(&self) -> Extent2D {
        self.granularity
    }

    /// Two sampled images for SDR transforms, ICC output or a client over blur.
    #[inline]
    pub fn two_set_layout(&self) -> Handle {
        self.two_set_layout
    }

    #[inline]
    pub fn display_layout(&self) -> Handle {
        self.display_layout
    }

    /// # Safety
    ///
    /// No pending command may use the handles, and `device` created them.
    pub unsafe fn destroy(&self, device: Handle, functions: &GraphicsFns) {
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
    pub(crate) fn create_output_layouts(&mut self) -> Result<()> {
        self.hdr.pass =
            self.render_pass(VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_IMAGE_LAYOUT_GENERAL)?;
        // SAFETY: this device owns the live pass just created and the output is writable.
        unsafe {
            (self.functions.area_granularity)(
                self.device.device(),
                self.hdr.pass,
                &mut self.hdr.granularity,
            )
        };
        self.hdr.two_set_layout = self.pipeline_layout_sets(&[self.set_layout; 2])?;
        self.hdr.display_layout = self.pipeline_layout_sets(&[self.set_layout; 3])?;
        Ok(())
    }

    /// Only calibrated PQ output samples a second descriptor set for the ICC cube.
    pub fn encode_pipeline(&self, calibrated: bool) -> Result<(Handle, Handle)> {
        let (kind, layout) = if calibrated {
            (OutputPipeline::IccPq, self.hdr.two_set_layout)
        } else {
            (OutputPipeline::Encode, self.layout)
        };

        Ok((self.output_pipeline(kind)?, layout))
    }

    /// Builds one pipeline a later frame may need first per call, after a frame
    /// completed, so none is first compiled inside a frame: the effects of every
    /// desktop (blur, its float colour pass, shadow), then the counterpart of the PQ
    /// path in use. A failed build is left to its first real use.
    pub fn prebuild_step(&self) {
        use OutputPipeline::{Color, Frosted, Shadow};
        const EFFECTS: [OutputPipeline; 3] = [Frosted, Color, Shadow];

        let next = self.prebuilt.get();
        let kind = match EFFECTS.get(next) {
            Some(kind) => Some(*kind),
            None if next == EFFECTS.len() => self.other_pq_path(),
            None => None,
        };
        let Some(kind) = kind else {
            return;
        };

        self.prebuilt.set(next + 1);
        stilra_sys::opt_active!("vk-pipeline-prebuild");
        // A failure here comes back from the draw that needs the pipeline.
        if let Err(error) = self.output_pipeline(kind) {
            eprintln!("stilra: prebuilding a Vulkan pipeline failed: {error}");
        }
    }

    /// An uncalibrated PQ output switches between direct and blended frames, for example
    /// when a menu opens. Outputs without PQ or with an ICC cube use neither pipeline.
    fn other_pq_path(&self) -> Option<OutputPipeline> {
        use OutputPipeline::{ColorPq, Encode};

        match (self.has_built(ColorPq), self.has_built(Encode)) {
            (true, false) => Some(Encode),
            (false, true) => Some(ColorPq),
            _ => None,
        }
    }

    pub fn has_built(&self, kind: OutputPipeline) -> bool {
        !self.hdr.pipelines[kind as usize].get().is_null()
    }

    /// Build only the requested effect or correction. Keep each successful build
    /// on the shared device across canvas resizes, target swaps and mode changes.
    pub fn output_pipeline(&self, kind: OutputPipeline) -> Result<Handle> {
        use OutputPipeline::{
            Color, ColorPq, Display, Encode, Frosted, IccPq, IccSdr, Sdr, Shadow, ShadowPq,
        };

        let slot = &self.hdr.pipelines[kind as usize];
        if !slot.get().is_null() {
            return Ok(slot.get());
        }

        let hdr = &self.hdr;
        let (code, pass, layout, blend) = match kind {
            Frosted => (shaders::FROSTED, self.pass, hdr.two_set_layout, true),
            Color => (shaders::COLOR, self.float_pass, self.layout, true),
            ColorPq => (shaders::COLOR_PQ, hdr.pass, self.layout, false),
            Encode => (shaders::ENCODE, hdr.pass, self.layout, false),
            Sdr => (shaders::SDR, self.pass, hdr.two_set_layout, true),
            IccSdr => (shaders::ICC, self.pass, hdr.two_set_layout, true),
            IccPq => (shaders::ICC, hdr.pass, hdr.two_set_layout, true),
            Display => (shaders::DISPLAY, hdr.pass, hdr.display_layout, false),
            Shadow => (shaders::SHADOW, self.layer_pass, self.layout, false),
            ShadowPq => (shaders::SHADOW, hdr.pass, self.layout, false),
        };

        // SAFETY: checked-in SPIR-V.
        let vertex = unsafe { self.module(shaders::QUAD) }?;
        // SAFETY: as above.
        let result = unsafe { self.module(code) }.and_then(|fragment| {
            let pipeline = self.build_pipeline(vertex, fragment, pass, layout, blend);
            // SAFETY: creation returned and consumed the module synchronously.
            unsafe { (self.functions.destroy_shader)(self.device.device(), fragment, null()) };
            pipeline
        });

        // SAFETY: the module was created above and is no longer in use.
        unsafe { (self.functions.destroy_shader)(self.device.device(), vertex, null()) };

        let pipeline = result?;
        slot.set(pipeline);
        Ok(pipeline)
    }
}
