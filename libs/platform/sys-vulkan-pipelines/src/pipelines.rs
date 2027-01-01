use super::constants::{
    VK_FORMAT_B8G8R8A8_UNORM, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_SAMPLE_COUNT_1_BIT,
};
use super::ffi::*;

use super::hdr_pipelines::HdrPipelines;
use super::hdr_scene_pipelines::HdrScenePipelines;
use super::{Device, check};
use crate::shaders;
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// `VK_FORMAT_R16G16B16A16_SFLOAT` from vulkan_core.h; mandatory for
/// sampling, color attachments and blending.
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;

/// Index of the blur pipeline in `QuadPipelines::pipelines`.
pub const BLUR_PIPELINE: usize = 3;

/// `VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE` from vulkan_core.h.
const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE: u32 = 2;

/// `VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER` from vulkan_core.h.
pub const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;

/// `VK_IMAGE_VIEW_TYPE_2D` from vulkan_core.h.
pub const VK_IMAGE_VIEW_TYPE_2D: u32 = 1;

/// `VK_SHADER_STAGE_FRAGMENT_BIT` from vulkan_core.h.
pub const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x10;

/// `VK_PIPELINE_BIND_POINT_GRAPHICS` from vulkan_core.h.
pub const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;

/// Index of the solid color pipeline in `QuadPipelines::pipelines`.
pub const FILL_PIPELINE: usize = 0;

/// FILL and BLIT also have a variant without blending in `QuadPipelines::opaque`,
/// for draws whose every written pixel has alpha one.
pub const OPAQUE_PIPELINES: usize = 2;

/// Vertices of one quad, drawn as a triangle strip by the `QUAD` vertex shader.
pub const QUAD_VERTEX_COUNT: u32 = 4;

mod handles;

/// Graphics state shared by BGRA8 output targets on one device.
///
/// Every handle starts null and is filled in construction order, so `Drop`
/// releases a partially constructed value correctly.
pub struct QuadPipelines {
    pub(crate) device: Rc<Device>,
    pub(crate) functions: GraphicsFns,
    /// Whether `sim_counters` command hooks, submit timing and SHM import accounting are active.
    pub(crate) instrumented: bool,
    /// Single-subpass render pass that keeps the color attachment in
    /// `COLOR_ATTACHMENT_OPTIMAL` and loads its previous contents.
    pub(crate) pass: Handle,
    /// One fragment-stage combined image sampler at binding 0.
    pub(crate) set_layout: Handle,
    /// Clamp-to-edge samplers for nearest and linear sampling.
    pub(crate) sampler: Handle,
    pub(crate) linear_sampler: Handle,
    /// Pipeline layout: `set_layout` plus one fragment push range sized for
    /// `shaders::Color`, the largest push payload (128 bytes, the guaranteed limit).
    pub(crate) layout: Handle,
    /// FILL, BLIT, ROUNDED and BLUR pipelines, in that order.
    pub(crate) pipelines: [Handle; 4],
    /// FILL and BLIT without blending, for draws known to write alpha one.
    pub(crate) opaque: [Handle; OPAQUE_PIPELINES],
    /// Opaque unit-opacity, unit-gain, uncropped BLIT.
    pub(crate) simple_blit: Handle,
    /// Like `pass`, but the attachment stays in `GENERAL` so effect layers
    /// can be sampled after it. Compatible with every pipeline above.
    pub(crate) layer_pass: Handle,
    /// Single-subpass `GENERAL` render pass for RGBA16F blur intermediates.
    pub(crate) float_pass: Handle,
    /// BLUR pipeline for `float_pass`.
    pub(crate) float_blur: Handle,
    /// Render pass and pipelines of the HDR output stage.
    pub(crate) hdr: HdrPipelines,
    /// Lazy render pass and pipelines of the unified 10-bpc Gamma 2.2 HDR scene.
    pub(crate) hdr_scene: HdrScenePipelines,
    /// Persistent pipeline cache (`pipeline_cache.rs`); null when off.
    pub(crate) cache: Handle,
    /// Byte size of the cache when last loaded or saved.
    pub cache_size: usize,
    /// Next effect pipeline `prebuild_step` builds.
    pub prebuilt: std::cell::Cell<usize>,
}

impl QuadPipelines {
    pub fn new(device: Rc<Device>) -> Result<Self> {
        let proc = device.instance().functions().device_proc;
        // SAFETY: the instance's own lookup and the live device.
        let mut functions = unsafe { GraphicsFns::load(proc, device.device()) }?;
        let instrumented = super::sim_counters::should_instrument(device.is_lavapipe());
        if instrumented {
            super::sim_counters::instrument(&mut functions);
            #[cfg(feature = "per-thread-counters")]
            super::sim_counters::keep_driver_loaded(&device);
        }
        let mut state = Self {
            device,
            functions,
            instrumented,
            pass: null_mut(),
            set_layout: null_mut(),
            sampler: null_mut(),
            linear_sampler: null_mut(),
            layout: null_mut(),
            pipelines: [null_mut(); 4],
            opaque: [null_mut(); OPAQUE_PIPELINES],
            simple_blit: null_mut(),
            layer_pass: null_mut(),
            float_pass: null_mut(),
            float_blur: null_mut(),
            hdr: HdrPipelines::default(),
            hdr_scene: HdrScenePipelines::default(),
            cache: null_mut(),
            cache_size: 0,
            prebuilt: std::cell::Cell::new(0),
        };
        // opt-switch: owner=lead since=2026-12-17 hw-only
        state.create_cache();

        let attachment = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        state.pass = state.render_pass(VK_FORMAT_B8G8R8A8_UNORM, attachment)?;
        state.layer_pass = state.render_pass(VK_FORMAT_B8G8R8A8_UNORM, VK_IMAGE_LAYOUT_GENERAL)?;
        state.float_pass =
            state.render_pass(VK_FORMAT_R16G16B16A16_SFLOAT, VK_IMAGE_LAYOUT_GENERAL)?;
        state.create_layout()?;
        state.sampler = state.create_sampler(0)?;
        state.linear_sampler = state.create_sampler(1)?;

        // SAFETY: checked-in SPIR-V.
        let vertex = unsafe { state.module(shaders::QUAD) }?;
        let result = state.create_pipelines(vertex);

        // SAFETY: `vertex` is a live module of this device, and pipeline creation
        // has returned; it consumes shader code synchronously.
        unsafe { (state.functions.destroy_shader)(state.device.device(), vertex, null()) };
        result?;
        state.create_output_layouts()?;
        state.release_cache();
        super::llvm_trim::release_radeon(state.device.driver());

        Ok(state)
    }

    /// Creates a single-subpass render pass that loads and stores one color
    /// attachment of `format`, kept in `layout` throughout.
    pub(crate) fn render_pass(&self, format: u32, layout: u32) -> Result<Handle> {
        let attachment = AttachmentDescription {
            format,
            samples: VK_SAMPLE_COUNT_1_BIT,
            initial_layout: layout,
            final_layout: layout,
            ..Default::default()
        };

        let color = AttachmentReference {
            attachment: 0,
            layout,
        };

        let subpass = SubpassDescription {
            color_attachment_count: 1,
            p_color_attachments: &color,
            ..Default::default()
        };

        let info = RenderPassCreateInfo {
            attachment_count: 1,
            p_attachments: &attachment,
            subpass_count: 1,
            p_subpasses: &subpass,
            ..Default::default()
        };

        let mut pass = null_mut();

        // SAFETY: all pointers describe live arrays of one element.
        unsafe {
            check(
                (self.functions.create_pass)(self.device.device(), &info, null(), &mut pass),
                "vkCreateRenderPass",
            )?
        };

        Ok(pass)
    }

    fn create_layout(&mut self) -> Result<()> {
        let binding = DescriptorSetLayoutBinding {
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: 1,
            stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
            ..Default::default()
        };

        let set = DescriptorSetLayoutCreateInfo {
            binding_count: 1,
            p_bindings: &binding,
            ..Default::default()
        };

        // SAFETY: one live binding, no immutable samplers.
        unsafe {
            check(
                (self.functions.create_set_layout)(
                    self.device.device(),
                    &set,
                    null(),
                    &mut self.set_layout,
                ),
                "vkCreateDescriptorSetLayout",
            )?
        };

        self.layout = self.pipeline_layout(self.set_layout)?;

        Ok(())
    }

    /// Creates a pipeline layout of `set_layout` plus one fragment push range
    /// sized for the largest push payload.
    pub(crate) fn pipeline_layout(&self, set_layout: Handle) -> Result<Handle> {
        self.pipeline_layout_sets(&[set_layout])
    }

    pub(crate) fn pipeline_layout_sets(&self, sets: &[Handle]) -> Result<Handle> {
        let range = PushConstantRange {
            stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
            offset: 0,
            size: size_of::<shaders::Color>() as u32,
        };

        let info = PipelineLayoutCreateInfo {
            set_layout_count: sets.len() as u32,
            p_set_layouts: sets.as_ptr(),
            push_constant_range_count: 1,
            p_push_constant_ranges: &range,
            ..Default::default()
        };

        let mut layout = null_mut();

        // SAFETY: descriptor layout belongs to device. All shader pushes fit range.
        unsafe {
            check(
                (self.functions.create_layout)(self.device.device(), &info, null(), &mut layout),
                "vkCreatePipelineLayout",
            )?;
        }

        Ok(layout)
    }

    fn create_sampler(&self, filter: u32) -> Result<Handle> {
        let sampler = SamplerCreateInfo {
            mag_filter: filter,
            min_filter: filter,
            address_mode_u: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            address_mode_v: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            address_mode_w: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            ..Default::default()
        };

        let mut handle = null_mut();

        // SAFETY: single-level normalized-coordinate sampler requires no optional
        // device features; both arguments live through the call.
        unsafe {
            check(
                (self.functions.create_sampler)(
                    self.device.device(),
                    &sampler,
                    null(),
                    &mut handle,
                ),
                "vkCreateSampler",
            )
        }?;

        Ok(handle)
    }

    /// # Safety
    ///
    /// `words` must be SPIR-V this device accepts.
    pub unsafe fn module(&self, words: &'static [u32]) -> Result<Handle> {
        let info = ShaderModuleCreateInfo {
            code_size: size_of_val(words),
            p_code: words.as_ptr(),
            ..Default::default()
        };

        let mut module = null_mut();

        // SAFETY: callers supply only checked-in, word-aligned SPIR-V.
        unsafe {
            check(
                (self.functions.create_shader)(self.device.device(), &info, null(), &mut module),
                "vkCreateShaderModule",
            )?
        };

        Ok(module)
    }

    fn create_pipelines(&mut self, vertex: Handle) -> Result<()> {
        let fragment_shaders = [
            shaders::FILL,
            shaders::BLIT,
            shaders::ROUNDED,
            shaders::BLUR,
        ];

        for (index, code) in fragment_shaders.into_iter().enumerate() {
            // SAFETY: checked-in SPIR-V.
            let fragment = unsafe { self.module(code) }?;
            // BLUR writes alpha one, so blending would leave its output unchanged.
            let blend = index != BLUR_PIPELINE;
            let build = |pass| self.build_pipeline(vertex, fragment, pass, self.layout, blend);
            let result = build(self.pass);
            let float = (index == BLUR_PIPELINE).then(|| build(self.float_pass));
            let opaque = (index < OPAQUE_PIPELINES)
                .then(|| self.build_pipeline(vertex, fragment, self.pass, self.layout, false));

            // SAFETY: module creation succeeded; pipeline creation has returned.
            unsafe { (self.functions.destroy_shader)(self.device.device(), fragment, null()) };
            self.pipelines[index] = result?;

            if let Some(float) = float {
                self.float_blur = float?;
            }

            if let Some(opaque) = opaque {
                self.opaque[index] = opaque?;
            }
        }

        self.create_simple_blit(vertex)
    }

    /// Creates a blending pipeline for the BGRA8 render pass.
    ///
    /// # Safety
    ///
    /// `vertex`, `fragment` and `layout` must be live objects of this device, and the
    /// shaders must fit the layout and the quad pipeline state.
    ///
    /// ```compile_fail,E0133
    /// fn probe(graphics: &stilra_sys_vulkan_pipelines::QuadPipelines) {
    ///     let bogus = std::ptr::null_mut();
    ///     let _ = graphics.pipeline_with(bogus, bogus, bogus);
    /// }
    /// ```
    pub unsafe fn pipeline_with(
        &self,
        vertex: Handle,
        fragment: Handle,
        layout: Handle,
    ) -> Result<Handle> {
        self.build_pipeline(vertex, fragment, self.pass, layout, true)
    }
}

impl Drop for QuadPipelines {
    fn drop(&mut self) {
        let device = self.device.device();
        self.release_cache();

        // SAFETY: state owns every handle, including during partial construction.
        // Destroy functions accept null handles.
        unsafe {
            (self.functions.destroy_sampler)(device, self.sampler, null());
            (self.functions.destroy_sampler)(device, self.linear_sampler, null());

            for pipeline in self
                .pipelines
                .into_iter()
                .chain(self.opaque)
                .chain([self.simple_blit])
            {
                (self.functions.destroy_pipeline)(device, pipeline, null());
            }

            (self.functions.destroy_pipeline)(device, self.float_blur, null());
            self.hdr_scene.destroy(device, &self.functions);
            self.hdr.destroy(device, &self.functions);
            (self.functions.destroy_layout)(device, self.layout, null());
            (self.functions.destroy_set_layout)(device, self.set_layout, null());

            for pass in [self.pass, self.layer_pass, self.float_pass] {
                (self.functions.destroy_pass)(device, pass, null());
            }
        }
    }
}
