//! Entry points for render passes, pipelines, render targets and textures.

use super::*;

dispatch!(GraphicsFns {
    create_pass: "vkCreateRenderPass"(
        Handle, *const RenderPassCreateInfo, Alloc, *mut Handle
    ) -> i32,
    area_granularity: "vkGetRenderAreaGranularity"(Handle, Handle, *mut Extent2D) -> (),
    destroy_pass: "vkDestroyRenderPass"(Handle, Handle, Alloc) -> (),
    create_set_layout: "vkCreateDescriptorSetLayout"(
        Handle, *const DescriptorSetLayoutCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_set_layout: "vkDestroyDescriptorSetLayout"(Handle, Handle, Alloc) -> (),
    create_layout: "vkCreatePipelineLayout"(
        Handle, *const PipelineLayoutCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_layout: "vkDestroyPipelineLayout"(Handle, Handle, Alloc) -> (),
    create_shader: "vkCreateShaderModule"(
        Handle, *const ShaderModuleCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_shader: "vkDestroyShaderModule"(Handle, Handle, Alloc) -> (),
    create_pipelines: "vkCreateGraphicsPipelines"(
        Handle, Handle, u32, *const GraphicsPipelineCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_pipeline: "vkDestroyPipeline"(Handle, Handle, Alloc) -> (),
    create_cache: "vkCreatePipelineCache"(
        Handle, *const PipelineCacheCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_cache: "vkDestroyPipelineCache"(Handle, Handle, Alloc) -> (),
    cache_data: "vkGetPipelineCacheData"(Handle, Handle, *mut usize, *mut u8) -> i32,

    create_image: "vkCreateImage"(Handle, *const ImageCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_image: "vkDestroyImage"(Handle, Handle, Alloc) -> (),
    image_requirements: "vkGetImageMemoryRequirements"(
        Handle, Handle, *mut MemoryRequirements
    ) -> (),
    allocate_memory: "vkAllocateMemory"(
        Handle, *const MemoryAllocateInfo, Alloc, *mut Handle
    ) -> i32,
    free_memory: "vkFreeMemory"(Handle, Handle, Alloc) -> (),
    bind_image: "vkBindImageMemory"(Handle, Handle, Handle, u64) -> i32,
    create_view: "vkCreateImageView"(Handle, *const ImageViewCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_view: "vkDestroyImageView"(Handle, Handle, Alloc) -> (),
    create_framebuffer: "vkCreateFramebuffer"(
        Handle, *const FramebufferCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_framebuffer: "vkDestroyFramebuffer"(Handle, Handle, Alloc) -> (),
    memory_fd: "vkGetMemoryFdKHR"(Handle, *const MemoryGetFdInfoKHR, *mut i32) -> i32,
    subresource_layout: "vkGetImageSubresourceLayout"(
        Handle, Handle, *const ImageSubresource, *mut SubresourceLayout
    ) -> (),

    reset_pool: "vkResetCommandPool"(Handle, Handle, u32) -> i32,
    wait: "vkWaitForFences"(Handle, u32, *const Handle, u32, u64) -> i32,
    barrier: "vkCmdPipelineBarrier"(
        Handle, u32, u32, u32,
        u32, *const MemoryBarrier,
        u32, ConstVoid,
        u32, *const ImageMemoryBarrier
    ) -> (),
    begin_pass: "vkCmdBeginRenderPass"(Handle, *const RenderPassBeginInfo, u32) -> (),
    end_pass: "vkCmdEndRenderPass"(Handle) -> (),
    clear_attachments: "vkCmdClearAttachments"(Handle, u32, ConstVoid, u32, ConstVoid) -> (),
    bind_pipeline: "vkCmdBindPipeline"(Handle, u32, Handle) -> (),
    viewport: "vkCmdSetViewport"(Handle, u32, u32, *const Viewport) -> (),
    scissor: "vkCmdSetScissor"(Handle, u32, u32, *const Rect2D) -> (),
    push: "vkCmdPushConstants"(Handle, Handle, u32, u32, u32, ConstVoid) -> (),
    draw: "vkCmdDraw"(Handle, u32, u32, u32, u32) -> (),
    create_buffer: "vkCreateBuffer"(Handle, *const BufferCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_buffer: "vkDestroyBuffer"(Handle, Handle, Alloc) -> (),
    buffer_requirements: "vkGetBufferMemoryRequirements"(
        Handle, Handle, *mut MemoryRequirements
    ) -> (),
    bind_buffer: "vkBindBufferMemory"(Handle, Handle, Handle, u64) -> i32,
    map_memory: "vkMapMemory"(Handle, Handle, u64, u64, u32, *mut Handle) -> i32,
    unmap_memory: "vkUnmapMemory"(Handle, Handle) -> (),
    download: "vkCmdCopyImageToBuffer"(
        Handle, Handle, u32, Handle, u32, *const BufferImageCopy
    ) -> (),

    upload: "vkCmdCopyBufferToImage"(
        Handle, Handle, Handle, u32, u32, *const BufferImageCopy
    ) -> (),
    create_sampler: "vkCreateSampler"(Handle, *const SamplerCreateInfo, Alloc, *mut Handle) -> i32,
    destroy_sampler: "vkDestroySampler"(Handle, Handle, Alloc) -> (),
    create_conversion: "vkCreateSamplerYcbcrConversion"(
        Handle, *const SamplerYcbcrConversionCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_conversion: "vkDestroySamplerYcbcrConversion"(Handle, Handle, Alloc) -> (),
    create_descriptors: "vkCreateDescriptorPool"(
        Handle, *const DescriptorPoolCreateInfo, Alloc, *mut Handle
    ) -> i32,
    destroy_descriptors: "vkDestroyDescriptorPool"(Handle, Handle, Alloc) -> (),
    allocate_set: "vkAllocateDescriptorSets"(
        Handle, *const DescriptorSetAllocateInfo, *mut Handle
    ) -> i32,
    update_set: "vkUpdateDescriptorSets"(
        Handle, u32, *const WriteDescriptorSet, u32, ConstVoid
    ) -> (),
    bind_set: "vkCmdBindDescriptorSets"(
        Handle, u32, Handle, u32, u32, *const Handle, u32, *const u32
    ) -> (),
});
