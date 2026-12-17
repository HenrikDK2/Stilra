use super::structure_type::*;
use super::*;

layout! {
    #[s_type(VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO)]
    struct ShaderModuleCreateInfo(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        code_size: usize = 24,
        p_code: *const u32 = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO)]
    struct PipelineShaderStageCreateInfo(size 48, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        stage: u32 = 20,
        module: Handle = 24,
        p_name: *const std::ffi::c_char = 32,
        p_specialization_info: *const std::ffi::c_void = 40,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO)]
    struct PipelineVertexInputStateCreateInfo(size 48, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        vertex_binding_description_count: u32 = 20,
        p_vertex_binding_descriptions: *const std::ffi::c_void = 24,
        vertex_attribute_description_count: u32 = 32,
        p_vertex_attribute_descriptions: *const std::ffi::c_void = 40,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO)]
    struct PipelineInputAssemblyStateCreateInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        topology: u32 = 20,
        primitive_restart_enable: u32 = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO)]
    struct PipelineViewportStateCreateInfo(size 48, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        viewport_count: u32 = 20,
        p_viewports: *const Viewport = 24,
        scissor_count: u32 = 32,
        p_scissors: *const Rect2D = 40,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO)]
    struct PipelineRasterizationStateCreateInfo(size 64, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        depth_clamp_enable: u32 = 20,
        rasterizer_discard_enable: u32 = 24,
        polygon_mode: u32 = 28,
        cull_mode: u32 = 32,
        front_face: u32 = 36,
        depth_bias_enable: u32 = 40,
        depth_bias_constant_factor: f32 = 44,
        depth_bias_clamp: f32 = 48,
        depth_bias_slope_factor: f32 = 52,
        line_width: f32 = 56,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO)]
    struct PipelineMultisampleStateCreateInfo(size 48, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        rasterization_samples: u32 = 20,
        sample_shading_enable: u32 = 24,
        min_sample_shading: f32 = 28,
        p_sample_mask: *const std::ffi::c_void = 32,
        alpha_to_coverage_enable: u32 = 40,
        alpha_to_one_enable: u32 = 44,
    }
}

layout! {
    struct PipelineColorBlendAttachmentState(size 32, align 4) {
        blend_enable: u32 = 0,
        src_color_blend_factor: u32 = 4,
        dst_color_blend_factor: u32 = 8,
        color_blend_op: u32 = 12,
        src_alpha_blend_factor: u32 = 16,
        dst_alpha_blend_factor: u32 = 20,
        alpha_blend_op: u32 = 24,
        color_write_mask: u32 = 28,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO)]
    struct PipelineColorBlendStateCreateInfo(size 56, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        logic_op_enable: u32 = 20,
        logic_op: u32 = 24,
        attachment_count: u32 = 28,
        p_attachments: *const PipelineColorBlendAttachmentState = 32,
        blend_constants: [f32; 4] = 40,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO)]
    struct PipelineDynamicStateCreateInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        dynamic_state_count: u32 = 20,
        p_dynamic_states: *const std::ffi::c_void = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO)]
    struct GraphicsPipelineCreateInfo(size 144, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        stage_count: u32 = 20,
        p_stages: *const PipelineShaderStageCreateInfo = 24,
        p_vertex_input_state: *const PipelineVertexInputStateCreateInfo = 32,
        p_input_assembly_state: *const PipelineInputAssemblyStateCreateInfo = 40,
        p_tessellation_state: *const std::ffi::c_void = 48,
        p_viewport_state: *const PipelineViewportStateCreateInfo = 56,
        p_rasterization_state: *const PipelineRasterizationStateCreateInfo = 64,
        p_multisample_state: *const PipelineMultisampleStateCreateInfo = 72,
        p_depth_stencil_state: *const std::ffi::c_void = 80,
        p_color_blend_state: *const PipelineColorBlendStateCreateInfo = 88,
        p_dynamic_state: *const PipelineDynamicStateCreateInfo = 96,
        layout: Handle = 104,
        render_pass: Handle = 112,
        subpass: u32 = 120,
        base_pipeline_handle: Handle = 128,
        base_pipeline_index: i32 = 136,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO)]
    struct PipelineCacheCreateInfo(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        initial_data_size: usize = 24,
        p_initial_data: *const u8 = 32,
    }
}
