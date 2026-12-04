use super::*;
layout! { DescriptorSetLayoutBinding, 24, 8;
    binding: u32 = 0,
    descriptor_type: u32 = 4,
    descriptor_count: u32 = 8,
    stage_flags: u32 = 12,
    p_immutable_samplers: *const Handle = 16,
}
layout! { DescriptorSetLayoutCreateInfo, 32, 8, tag 32;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    binding_count: u32 = 20,
    p_bindings: *const DescriptorSetLayoutBinding = 24,
}
layout! { PushConstantRange, 12, 4;
    stage_flags: u32 = 0,
    offset: u32 = 4,
    size: u32 = 8,
}
layout! { PipelineLayoutCreateInfo, 48, 8, tag 30;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    set_layout_count: u32 = 20,
    p_set_layouts: *const Handle = 24,
    push_constant_range_count: u32 = 32,
    p_push_constant_ranges: *const PushConstantRange = 40,
}
layout! { ComponentMapping, 16, 4;
    r: u32 = 0,
    g: u32 = 4,
    b: u32 = 8,
    a: u32 = 12,
}
layout! { ImageViewCreateInfo, 80, 8, tag 15;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    image: Handle = 24,
    view_type: u32 = 32,
    format: u32 = 36,
    components: ComponentMapping = 40,
    subresource_range: ImageSubresourceRange = 56,
}
