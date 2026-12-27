//! Lazy render pass and graphics pipelines for the unified 10-bpc Gamma 2.2 HDR
//! compositing pipeline (`VK_FORMAT_A2B10G10R10_UNORM_PACK32`).
//!
//! Nothing here is created during `QuadPipelines::new`, so SDR-only sessions pay zero
//! render-pass or pipeline compilation cost.
use super::QuadPipelines;
use super::constants::{VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_IMAGE_LAYOUT_GENERAL};
use super::ffi::*;
use super::ycbcr::YcbcrPipelines;
use crate::shaders;
use std::cell::Cell;
use std::io::Result;
use std::ptr::{null, null_mut};

/// One slot per fixed shader, render pass, layout and blend mode of the unified HDR path.
#[derive(Clone, Copy)]
pub(super) enum HdrScenePipeline {
    Fill,
    FillOpaque,
    Blit,
    BlitOpaque,
    Rounded,
    Color,
    ColorOpaque,
    Blur,
    Frosted,
    Encode,
    Icc,
    HdrToSdr,
}

/// Slot index on `YcbcrPipelines::hdr` for Y'CbCr dma-buf textures in `hdr_scene_pass`.
#[derive(Clone, Copy)]
pub(super) enum YcbcrHdrKind {
    Blit = 0,
    Rounded = 1,
    Color = 2,
    ColorOpaque = 3,
}

/// Lazy handles owned by `QuadPipelines` for the unified 10-bpc Gamma 2.2 HDR scene.
pub(super) struct HdrScenePipelines {
    pass: Cell<Handle>,
    granularity: Cell<Extent2D>,
    pipelines: [Cell<Handle>; 12],
}

impl Default for HdrScenePipelines {
    fn default() -> Self {
        Self {
            pass: Cell::new(null_mut()),
            granularity: Cell::new(Extent2D::default()),
            pipelines: [const { Cell::new(null_mut()) }; 12],
        }
    }
}

impl HdrScenePipelines {
    /// # Safety
    ///
    /// No pending command may use the handles, and `device` created them.
    pub(super) unsafe fn destroy(&self, device: Handle, functions: &GraphicsFns) {
        // SAFETY: upheld by the caller. Unused slots contain null handles.
        unsafe {
            for pipeline in &self.pipelines {
                (functions.destroy_pipeline)(device, pipeline.get(), null());
            }

            (functions.destroy_pass)(device, self.pass.get(), null());
        }
    }
}

impl QuadPipelines {
    /// Returns the single-subpass `GENERAL` render pass for `A2B10G10R10_UNORM`,
    /// creating it lazily on the first HDR scene frame.
    pub(super) fn hdr_scene_pass(&self) -> Result<Handle> {
        let existing = self.hdr_scene.pass.get();
        if !existing.is_null() {
            return Ok(existing);
        }

        let pass = self.render_pass(VK_FORMAT_A2B10G10R10_UNORM_PACK32, VK_IMAGE_LAYOUT_GENERAL)?;
        let mut granularity = Extent2D::default();
        // SAFETY: this device owns `pass` just created above and `granularity` is writable.
        unsafe {
            (self.functions.area_granularity)(self.device.device, pass, &mut granularity);
        }

        self.hdr_scene.granularity.set(granularity);
        self.hdr_scene.pass.set(pass);
        Ok(pass)
    }

    /// Returns the requested unified HDR pipeline, compiling it lazily on first use.
    pub(super) fn hdr_scene_pipeline(&self, kind: HdrScenePipeline) -> Result<Handle> {
        use HdrScenePipeline::*;

        let slot = &self.hdr_scene.pipelines[kind as usize];
        let existing = slot.get();
        if !existing.is_null() {
            return Ok(existing);
        }

        let scene_pass = self.hdr_scene_pass()?;
        let (code, pass, layout, blend) = match kind {
            Fill => (shaders::FILL, scene_pass, self.layout, true),
            FillOpaque => (shaders::FILL, scene_pass, self.layout, false),
            Blit => (shaders::BLIT_HDR, scene_pass, self.layout, true),
            BlitOpaque => (shaders::BLIT_HDR, scene_pass, self.layout, false),
            Rounded => (shaders::ROUNDED_HDR, scene_pass, self.layout, true),
            Color => (shaders::COLOR_HDR, scene_pass, self.layout, true),
            ColorOpaque => (shaders::COLOR_HDR, scene_pass, self.layout, false),
            Blur => (shaders::BLUR_HDR, scene_pass, self.layout, false),
            Frosted => (
                shaders::FROSTED_HDR,
                scene_pass,
                self.hdr.two_set_layout,
                true,
            ),
            Encode => (shaders::ENCODE_HDR, self.hdr.pass, self.layout, false),
            Icc => (
                shaders::ICC_HDR,
                self.hdr.pass,
                self.hdr.two_set_layout,
                false,
            ),
            HdrToSdr => (shaders::HDR_TO_SDR, self.layer_pass, self.layout, false),
        };

        let pipeline = self.compile_quad_pipeline(code, pass, layout, blend)?;
        slot.set(pipeline);
        Ok(pipeline)
    }

    /// Lazily builds a `hdr_scene_pass` pipeline using `ycbcr`'s immutable-sampler layout.
    pub(super) fn ycbcr_hdr_pipeline(
        &self,
        ycbcr: &YcbcrPipelines,
        kind: YcbcrHdrKind,
    ) -> Result<Handle> {
        let slot = &ycbcr.hdr[kind as usize];
        let existing = slot.get();
        if !existing.is_null() {
            return Ok(existing);
        }

        let scene_pass = self.hdr_scene_pass()?;
        let (code, blend) = match kind {
            YcbcrHdrKind::Blit => (shaders::BLIT_HDR, true),
            YcbcrHdrKind::Rounded => (shaders::ROUNDED_HDR, true),
            YcbcrHdrKind::Color => (shaders::COLOR_HDR, true),
            YcbcrHdrKind::ColorOpaque => (shaders::COLOR_HDR, false),
        };

        let pipeline = self.compile_quad_pipeline(code, scene_pass, ycbcr.layout, blend)?;
        slot.set(pipeline);
        Ok(pipeline)
    }

    fn compile_quad_pipeline(
        &self,
        code: &'static [u32],
        pass: Handle,
        layout: Handle,
        blend: bool,
    ) -> Result<Handle> {
        let vertex = self.module(shaders::QUAD)?;
        let result = self.module(code).and_then(|fragment| {
            let pipeline = self.build_pipeline(vertex, fragment, pass, layout, blend);
            // SAFETY: creation returned and consumed the module synchronously.
            unsafe { (self.functions.destroy_shader)(self.device.device, fragment, null()) };
            pipeline
        });
        // SAFETY: `vertex` was created above and is no longer referenced.
        unsafe { (self.functions.destroy_shader)(self.device.device, vertex, null()) };
        result
    }
}
