//! Creation of one quad graphics pipeline: fixed-function state shared by every
//! quad pipeline, for a given render pass and pipeline layout.
use super::QuadPipelines;
use super::check;
use super::constants::VK_SAMPLE_COUNT_1_BIT;
use super::ffi::*;
use super::pipelines::VK_SHADER_STAGE_FRAGMENT_BIT;
use std::io::Result;
use std::ptr::{from_ref, null, null_mut};

/// `VK_SHADER_STAGE_VERTEX_BIT` from vulkan_core.h.
const VK_SHADER_STAGE_VERTEX_BIT: u32 = 0x1;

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

/// `VkSpecializationMapEntry` and `VkSpecializationInfo` from vulkan_core.h.
#[repr(C)]
struct SpecializationEntry {
    constant_id: u32,
    offset: u32,
    size: usize,
}

#[repr(C)]
struct Specialization {
    count: u32,
    entries: *const SpecializationEntry,
    size: usize,
    data: *const u32,
}

const _: () = {
    assert!(size_of::<SpecializationEntry>() == 16);
    assert!(size_of::<Specialization>() == 32);
    assert!(std::mem::offset_of!(Specialization, entries) == 8);
    assert!(std::mem::offset_of!(Specialization, size) == 16);
    assert!(std::mem::offset_of!(Specialization, data) == 24);
};

fn stages(vertex: Handle, fragment: Handle) -> [PipelineShaderStageCreateInfo; 2] {
    [
        (VK_SHADER_STAGE_VERTEX_BIT, vertex),
        (VK_SHADER_STAGE_FRAGMENT_BIT, fragment),
    ]
    .map(|(stage, module)| PipelineShaderStageCreateInfo {
        stage,
        module,
        p_name: c"main".as_ptr(),
        ..Default::default()
    })
}

impl QuadPipelines {
    pub(crate) fn create_simple_blit(&mut self, vertex: Handle) -> Result<()> {
        // SAFETY: checked-in SPIR-V.
        let fragment = unsafe { self.module(crate::shaders::BLIT) }?;
        let data = 1u32;
        let entry = SpecializationEntry {
            constant_id: 0,
            offset: 0,
            size: size_of_val(&data),
        };
        let specialization = Specialization {
            count: 1,
            entries: &entry,
            size: size_of_val(&data),
            data: &data,
        };
        let mut stages = stages(vertex, fragment);
        stages[1].p_specialization_info = from_ref(&specialization).cast();
        let result = self.build_stages(&stages, self.pass, self.layout, false);

        // SAFETY: module creation succeeded; pipeline creation consumed the live
        // specialization entry and VkBool32 data synchronously before returning.
        unsafe { (self.functions.destroy_shader)(self.device.device(), fragment, null()) };
        self.simple_blit = result?;
        Ok(())
    }

    /// Creates one quad pipeline: no vertex input, dynamic viewport and scissor,
    /// and premultiplied-alpha blending when `blend`, else plain writes.
    pub(crate) fn build_pipeline(
        &self,
        vertex: Handle,
        fragment: Handle,
        pass: Handle,
        layout: Handle,
        blend: bool,
    ) -> Result<Handle> {
        self.build_stages(&stages(vertex, fragment), pass, layout, blend)
    }

    fn build_stages(
        &self,
        stages: &[PipelineShaderStageCreateInfo],
        pass: Handle,
        layout: Handle,
        blend: bool,
    ) -> Result<Handle> {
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
        // Without blending the factors are ignored and the source is written.
        let attachment = PipelineColorBlendAttachmentState {
            blend_enable: u32::from(blend),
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
            layout,
            render_pass: pass,
            ..Default::default()
        };

        let mut handle = null_mut();
        let timing = super::pipeline_timing::Measure::start();

        // SAFETY: all create structures and code modules live through this call.
        // A null pipeline cache is allowed.
        let status = unsafe {
            (self.functions.create_pipelines)(
                self.device.device(),
                self.cache,
                1,
                &info,
                null(),
                &mut handle,
            )
        };

        if let Some(timing) = timing {
            timing.finish(None);
        }

        check(status, "vkCreateGraphicsPipelines")?;

        Ok(handle)
    }
}
