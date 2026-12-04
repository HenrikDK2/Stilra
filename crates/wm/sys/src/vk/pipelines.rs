use super::ffi::*;
use super::{Device, check};
use crate::shaders;
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// Graphics state shared by BGRA8 output targets on one device.
pub struct QuadPipelines {
    pub(super) device: Rc<Device>,
    pub(super) functions: GraphicsFns,
    pub(super) pass: Handle,
    pub(super) set_layout: Handle,
    pub(super) sampler: Handle,
    pub(super) layout: Handle,
    pub(super) pipelines: [Handle; 3],
}

impl QuadPipelines {
    pub fn new(device: Rc<Device>) -> Result<Self> {
        let functions = GraphicsFns::load(device.instance.f.device_proc, device.device)?;
        let mut state = Self {
            device,
            functions,
            pass: null_mut(),
            set_layout: null_mut(),
            sampler: null_mut(),
            layout: null_mut(),
            pipelines: [null_mut(); 3],
        };
        state.create_pass()?;
        state.create_layout()?;
        let sampler = SamplerCreateInfo {
            address_mode_u: 2, // CLAMP_TO_EDGE; all filters NEAREST.
            address_mode_v: 2,
            address_mode_w: 2,
            ..Default::default()
        };
        // SAFETY: single-level normalized-coordinate sampler requires no optional device features.
        unsafe {
            check(
                (state.functions.create_sampler)(
                    state.device.device,
                    &sampler,
                    null(),
                    &mut state.sampler,
                ),
                "vkCreateSampler",
            )?
        };
        let vertex = state.module(shaders::QUAD)?;
        let result = state.create_pipelines(vertex);
        // SAFETY: pipeline creation consumes shader code synchronously.
        unsafe { (state.functions.destroy_shader)(state.device.device, vertex, null()) };
        result?;
        Ok(state)
    }

    fn create_pass(&mut self) -> Result<()> {
        let attachment = AttachmentDescription {
            format: 44, // B8G8R8A8_UNORM
            samples: 1,
            initial_layout: 2, // COLOR_ATTACHMENT_OPTIMAL
            final_layout: 2,
            ..Default::default()
        };
        let color = AttachmentReference {
            attachment: 0,
            layout: 2,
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
        // SAFETY: all pointers describe live arrays of one element.
        unsafe {
            check(
                (self.functions.create_pass)(self.device.device, &info, null(), &mut self.pass),
                "vkCreateRenderPass",
            )
        }
    }

    fn create_layout(&mut self) -> Result<()> {
        let binding = DescriptorSetLayoutBinding {
            descriptor_type: 1, // COMBINED_IMAGE_SAMPLER
            descriptor_count: 1,
            stage_flags: 16, // FRAGMENT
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
            stage_flags: 16,
            offset: 0,
            size: size_of::<shaders::Rounded>() as u32,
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
        for (i, code) in [shaders::FILL, shaders::BLIT, shaders::ROUNDED]
            .into_iter()
            .enumerate()
        {
            let fragment = self.module(code)?;
            let result = self.pipeline(vertex, fragment);
            // SAFETY: module creation succeeded; pipeline creation has returned.
            unsafe { (self.functions.destroy_shader)(self.device.device, fragment, null()) };
            self.pipelines[i] = result?;
        }
        Ok(())
    }

    fn pipeline(&self, vertex: Handle, fragment: Handle) -> Result<Handle> {
        let stages =
            [(1, vertex), (16, fragment)].map(|(stage, module)| PipelineShaderStageCreateInfo {
                stage,
                module,
                p_name: c"main".as_ptr(),
                ..Default::default()
            });
        let input = PipelineVertexInputStateCreateInfo::default();
        let assembly = PipelineInputAssemblyStateCreateInfo {
            topology: 4,
            ..Default::default()
        }; // TRIANGLE_STRIP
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
            rasterization_samples: 1,
            ..Default::default()
        };
        let attachment = PipelineColorBlendAttachmentState {
            blend_enable: 1,
            src_color_blend_factor: 1, // ONE
            dst_color_blend_factor: 7, // ONE_MINUS_SRC_ALPHA
            src_alpha_blend_factor: 1,
            dst_alpha_blend_factor: 7,
            color_write_mask: 15,
            ..Default::default()
        };
        let blend = PipelineColorBlendStateCreateInfo {
            attachment_count: 1,
            p_attachments: &attachment,
            ..Default::default()
        };
        let dynamic_states = [0u32, 1]; // VIEWPORT, SCISSOR
        let dynamic = PipelineDynamicStateCreateInfo {
            dynamic_state_count: 2,
            p_dynamic_states: dynamic_states.as_ptr().cast(),
            ..Default::default()
        };
        let info = GraphicsPipelineCreateInfo {
            stage_count: 2,
            p_stages: stages.as_ptr(),
            p_vertex_input_state: &input,
            p_input_assembly_state: &assembly,
            p_viewport_state: &viewport,
            p_rasterization_state: &raster,
            p_multisample_state: &samples,
            p_color_blend_state: &blend,
            p_dynamic_state: &dynamic,
            layout: self.layout,
            render_pass: self.pass,
            ..Default::default()
        };
        let mut handle = null_mut();
        // SAFETY: all create structures and code modules live through this call.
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
            (self.functions.destroy_layout)(device, self.layout, null());
            (self.functions.destroy_set_layout)(device, self.set_layout, null());
            (self.functions.destroy_pass)(device, self.pass, null());
        }
    }
}
