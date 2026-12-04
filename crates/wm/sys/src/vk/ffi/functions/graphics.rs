use super::*;

dispatch!(GraphicsFns {
    create_pass: "vkCreateRenderPass"(Handle,*const RenderPassCreateInfo,Alloc,*mut Handle)->i32,
    destroy_pass: "vkDestroyRenderPass"(Handle,Handle,Alloc)->(),
    create_set_layout: "vkCreateDescriptorSetLayout"(Handle,*const DescriptorSetLayoutCreateInfo,Alloc,*mut Handle)->i32,
    destroy_set_layout: "vkDestroyDescriptorSetLayout"(Handle,Handle,Alloc)->(),
    create_layout: "vkCreatePipelineLayout"(Handle,*const PipelineLayoutCreateInfo,Alloc,*mut Handle)->i32,
    destroy_layout: "vkDestroyPipelineLayout"(Handle,Handle,Alloc)->(),
    create_shader: "vkCreateShaderModule"(Handle,*const ShaderModuleCreateInfo,Alloc,*mut Handle)->i32,
    destroy_shader: "vkDestroyShaderModule"(Handle,Handle,Alloc)->(),
    create_pipelines: "vkCreateGraphicsPipelines"(Handle,Handle,u32,*const GraphicsPipelineCreateInfo,Alloc,*mut Handle)->i32,
    destroy_pipeline: "vkDestroyPipeline"(Handle,Handle,Alloc)->(),
});
