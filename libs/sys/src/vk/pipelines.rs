use super::ffi::*;
use super::texture::{
    VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL, VK_SAMPLE_COUNT_1_BIT,
};

use super::{Device, check};
use crate::shaders;
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// `VK_FORMAT_B8G8R8A8_UNORM` from vulkan_core.h.
pub(super) const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;

/// `VK_FORMAT_R16G16B16A16_SFLOAT` from vulkan_core.h; mandatory for
/// sampling, color attachments and blending.
pub(super) const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;

/// Index of the blur pipeline in `QuadPipelines::pipelines`.
pub(super) const BLUR_PIPELINE: usize = 3;

/// `VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE` from vulkan_core.h.
const VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE: u32 = 2;

/// `VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER` from vulkan_core.h.
pub(super) const VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER: u32 = 1;

/// `VK_IMAGE_VIEW_TYPE_2D` from vulkan_core.h.
pub(super) const VK_IMAGE_VIEW_TYPE_2D: u32 = 1;

// `VkShaderStageFlagBits` from vulkan_core.h.
const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x1;
pub(super) const VK_SHADER_STAGE_FRAGMENT_BIT: u32 = 0x10;

/// `VK_PIPELINE_BIND_POINT_GRAPHICS` from vulkan_core.h.
pub(super) const VK_PIPELINE_BIND_POINT_GRAPHICS: u32 = 0;

/// `VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP` from vulkan_core.h.
const VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP: u32 = 4;

// `VkBlendFactor` values from vulkan_core.h.
const VK_BLEND_FACTOR_ONE: u32 = 1;
const VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA: u32 = 7;

/// `VkColorComponentFlagBits` R | G | B | A from vulkan_core.h.
const VK_COLOR_COMPONENT_RGBA: u32 = 0xF;

// `VkDynamicState` values from vulkan_core.h.
const VK_DYNAMIC_STATE_VIEWPORT: u32 = 0;
const VK_DYNAMIC_STATE_SCISSOR: u32 = 1;

/// Index of the solid color pipeline in `QuadPipelines::pipelines`.
pub(super) const FILL_PIPELINE: usize = 0;

/// Vertices of one quad, drawn as a triangle strip by the `QUAD` vertex shader.
pub(super) const QUAD_VERTEX_COUNT: u32 = 4;

/// Graphics state shared by BGRA8 output targets on one device.
///
/// Every handle starts null and is filled in construction order, so `Drop`
/// releases a partially constructed value correctly.
pub struct QuadPipelines {
    pub(super) device: Rc<Device>,
    pub(super) functions: GraphicsFns,
    /// Single-subpass render pass that keeps the color attachment in
    /// `COLOR_ATTACHMENT_OPTIMAL` and loads its previous contents.
    pub(super) pass: Handle,
    /// One fragment-stage combined image sampler at binding 0.
    pub(super) set_layout: Handle,
    /// Nearest-filter, clamp-to-edge sampler shared by all textures.
    pub(super) sampler: Handle,
    /// Pipeline layout: `set_layout` plus one fragment push range sized for
    /// `shaders::Rounded`, the largest push payload.
    pub(super) layout: Handle,
    /// FILL, BLIT, ROUNDED and BLUR pipelines, in that order.
    pub(super) pipelines: [Handle; 4],
    /// Like `pass`, but the attachment stays in `GENERAL` so effect layers
    /// can be sampled after it. Compatible with every pipeline above.
    pub(super) layer_pass: Handle,
    /// Single-subpass `GENERAL` render pass for RGBA16F blur intermediates.
    pub(super) float_pass: Handle,
    /// BLUR pipeline for `float_pass`.
    pub(super) float_blur: Handle,
}

impl QuadPipelines {
    pub fn new(device: Rc<Device>) -> Result<Self> {
        let functions = GraphicsFns::load(device.instance.functions.device_proc, device.device)?;
        let mut state = Self {
            device,
            functions,
            pass: null_mut(),
            set_layout: null_mut(),
            sampler: null_mut(),
            layout: null_mut(),
            pipelines: [null_mut(); 4],
            layer_pass: null_mut(),
            float_pass: null_mut(),
            float_blur: null_mut(),
        };

        let attachment = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
        state.pass = state.render_pass(VK_FORMAT_B8G8R8A8_UNORM, attachment)?;
        state.layer_pass = state.render_pass(VK_FORMAT_B8G8R8A8_UNORM, VK_IMAGE_LAYOUT_GENERAL)?;
        state.float_pass =
            state.render_pass(VK_FORMAT_R16G16B16A16_SFLOAT, VK_IMAGE_LAYOUT_GENERAL)?;
        state.create_layout()?;
        state.create_sampler()?;

        let vertex = state.module(shaders::QUAD)?;
        let result = state.create_pipelines(vertex);

        // SAFETY: `vertex` is a live module of this device, and pipeline creation
        // has returned; it consumes shader code synchronously.
        unsafe { (state.functions.destroy_shader)(state.device.device, vertex, null()) };
        result?;

        Ok(state)
    }

    /// Creates a single-subpass render pass that loads and stores one color
    /// attachment of `format`, kept in `layout` throughout.
    fn render_pass(&self, format: u32, layout: u32) -> Result<Handle> {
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
                (self.functions.create_pass)(self.device.device, &info, null(), &mut pass),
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
                    self.device.device,
                    &set,
                    null(),
                    &mut self.set_layout,
                ),
                "vkCreateDescriptorSetLayout",
            )?
        };

        let range = PushConstantRange {
            stage_flags: VK_SHADER_STAGE_FRAGMENT_BIT,
            offset: 0,
            size: size_of::<shaders::Rounded>().max(size_of::<shaders::Blur>()) as u32,
        };

        let info = PipelineLayoutCreateInfo {
            set_layout_count: 1,
            p_set_layouts: &self.set_layout,
            push_constant_range_count: 1,
            p_push_constant_ranges: &range,
            ..Default::default()
        };

        // SAFETY: descriptor layout belongs to device. All shader pushes fit range.
        unsafe {
            check(
                (self.functions.create_layout)(self.device.device, &info, null(), &mut self.layout),
                "vkCreatePipelineLayout",
            )
        }
    }

    fn create_sampler(&mut self) -> Result<()> {
        // Zeroed filter and mipmap modes select NEAREST.
        let sampler = SamplerCreateInfo {
            address_mode_u: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            address_mode_v: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            address_mode_w: VK_SAMPLER_ADDRESS_MODE_CLAMP_TO_EDGE,
            ..Default::default()
        };

        // SAFETY: single-level normalized-coordinate sampler requires no optional
        // device features; `sampler` lives through the call.
        unsafe {
            check(
                (self.functions.create_sampler)(
                    self.device.device,
                    &sampler,
                    null(),
                    &mut self.sampler,
                ),
                "vkCreateSampler",
            )
        }
    }

    fn module(&self, words: &'static [u32]) -> Result<Handle> {
        let info = ShaderModuleCreateInfo {
            code_size: size_of_val(words),
            p_code: words.as_ptr(),
            ..Default::default()
        };

        let mut module = null_mut();

        // SAFETY: callers supply only checked-in, word-aligned SPIR-V.
        unsafe {
            check(
                (self.functions.create_shader)(self.device.device, &info, null(), &mut module),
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
            let fragment = self.module(code)?;
            let result = self.pipeline(vertex, fragment, self.pass);
            let float =
                (index == BLUR_PIPELINE).then(|| self.pipeline(vertex, fragment, self.float_pass));

            // SAFETY: module creation succeeded; pipeline creation has returned.
            unsafe { (self.functions.destroy_shader)(self.device.device, fragment, null()) };
            self.pipelines[index] = result?;

            if let Some(float) = float {
                self.float_blur = float?;
            }
        }

        Ok(())
    }

    /// Creates one quad pipeline for `pass`: no vertex input, premultiplied-alpha
    /// blending, and dynamic viewport and scissor. BLUR writes alpha one, so
    /// blending leaves its output unchanged.
    fn pipeline(&self, vertex: Handle, fragment: Handle, pass: Handle) -> Result<Handle> {
        let stages = [
            (VK_SHADER_STAGE_VERTEX_BIT, vertex),
            (VK_SHADER_STAGE_FRAGMENT_BIT, fragment),
        ]
        .map(|(stage, module)| PipelineShaderStageCreateInfo {
            stage,
            module,
            p_name: c"main".as_ptr(),
            ..Default::default()
        });
        let input = PipelineVertexInputStateCreateInfo::default();
        let assembly = PipelineInputAssemblyStateCreateInfo {
            topology: VK_PRIMITIVE_TOPOLOGY_TRIANGLE_STRIP,
            ..Default::default()
        };

        let viewport = PipelineViewportStateCreateInfo {
            viewport_count: 1,
            scissor_count: 1,
            ..Default::default()
        };

        let raster = PipelineRasterizationStateCreateInfo {
            line_width: 1.0,
            ..Default::default()
        };

        let samples = PipelineMultisampleStateCreateInfo {
            rasterization_samples: VK_SAMPLE_COUNT_1_BIT,
            ..Default::default()
        };

        // Premultiplied "over": result = source + destination * (1 - source alpha).
        let attachment = PipelineColorBlendAttachmentState {
            blend_enable: 1,
            src_color_blend_factor: VK_BLEND_FACTOR_ONE,
            dst_color_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            src_alpha_blend_factor: VK_BLEND_FACTOR_ONE,
            dst_alpha_blend_factor: VK_BLEND_FACTOR_ONE_MINUS_SRC_ALPHA,
            color_write_mask: VK_COLOR_COMPONENT_RGBA,
            ..Default::default()
        };

        let blend = PipelineColorBlendStateCreateInfo {
            attachment_count: 1,
            p_attachments: &attachment,
            ..Default::default()
        };

        let dynamic_states = [VK_DYNAMIC_STATE_VIEWPORT, VK_DYNAMIC_STATE_SCISSOR];
        let dynamic = PipelineDynamicStateCreateInfo {
            dynamic_state_count: dynamic_states.len() as u32,
            p_dynamic_states: dynamic_states.as_ptr().cast(),
            ..Default::default()
        };

        let info = GraphicsPipelineCreateInfo {
            stage_count: stages.len() as u32,
            p_stages: stages.as_ptr(),
            p_vertex_input_state: &input,
            p_input_assembly_state: &assembly,
            p_viewport_state: &viewport,
            p_rasterization_state: &raster,
            p_multisample_state: &samples,
            p_color_blend_state: &blend,
            p_dynamic_state: &dynamic,
            layout: self.layout,
            render_pass: pass,
            ..Default::default()
        };

        let mut handle = null_mut();

        // SAFETY: all create structures and code modules live through this call.
        // A null pipeline cache is allowed.
        unsafe {
            check(
                (self.functions.create_pipelines)(
                    self.device.device,
                    null_mut(),
                    1,
                    &info,
                    null(),
                    &mut handle,
                ),
                "vkCreateGraphicsPipelines",
            )?
        };

        Ok(handle)
    }
}

impl Drop for QuadPipelines {
    fn drop(&mut self) {
        let device = self.device.device;

        // SAFETY: state owns every handle, including during partial construction.
        // Destroy functions accept null handles.
        unsafe {
            (self.functions.destroy_sampler)(device, self.sampler, null());

            for pipeline in self.pipelines {
                (self.functions.destroy_pipeline)(device, pipeline, null());
            }

            (self.functions.destroy_pipeline)(device, self.float_blur, null());
            (self.functions.destroy_layout)(device, self.layout, null());
            (self.functions.destroy_set_layout)(device, self.set_layout, null());

            for pass in [self.pass, self.layer_pass, self.float_pass] {
                (self.functions.destroy_pass)(device, pass, null());
            }
        }
    }
}
