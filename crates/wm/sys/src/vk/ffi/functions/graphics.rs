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

    create_image: "vkCreateImage"(Handle,*const ImageCreateInfo,Alloc,*mut Handle)->i32,
    destroy_image: "vkDestroyImage"(Handle,Handle,Alloc)->(),
    image_requirements: "vkGetImageMemoryRequirements"(Handle,Handle,*mut MemoryRequirements)->(),
    allocate_memory: "vkAllocateMemory"(Handle,*const MemoryAllocateInfo,Alloc,*mut Handle)->i32,
    free_memory: "vkFreeMemory"(Handle,Handle,Alloc)->(),
    bind_image: "vkBindImageMemory"(Handle,Handle,Handle,u64)->i32,
    create_view: "vkCreateImageView"(Handle,*const ImageViewCreateInfo,Alloc,*mut Handle)->i32,
    destroy_view: "vkDestroyImageView"(Handle,Handle,Alloc)->(),
    create_framebuffer: "vkCreateFramebuffer"(Handle,*const FramebufferCreateInfo,Alloc,*mut Handle)->i32,
    destroy_framebuffer: "vkDestroyFramebuffer"(Handle,Handle,Alloc)->(),
    memory_fd: "vkGetMemoryFdKHR"(Handle,*const MemoryGetFdInfoKHR,*mut i32)->i32,
});
