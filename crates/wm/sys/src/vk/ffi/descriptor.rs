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
layout! { DescriptorPoolSize, 8, 4;
    descriptor_type: u32 = 0,
    descriptor_count: u32 = 4,
}
layout! { DescriptorPoolCreateInfo, 40, 8, tag 33;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    max_sets: u32 = 20,
    pool_size_count: u32 = 24,
    p_pool_sizes: *const DescriptorPoolSize = 32,
}
layout! { DescriptorSetAllocateInfo, 40, 8, tag 34;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    descriptor_pool: Handle = 16,
    descriptor_set_count: u32 = 24,
    p_set_layouts: *const Handle = 32,
}
layout! { DescriptorImageInfo, 24, 8;
    sampler: Handle = 0,
    image_view: Handle = 8,
    image_layout: u32 = 16,
}
layout! { WriteDescriptorSet, 64, 8, tag 35;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    dst_set: Handle = 16,
    dst_binding: u32 = 24,
    dst_array_element: u32 = 28,
    descriptor_count: u32 = 32,
    descriptor_type: u32 = 36,
    p_image_info: *const DescriptorImageInfo = 40,
    p_buffer_info: *const std::ffi::c_void = 48,
    p_texel_buffer_view: *const std::ffi::c_void = 56,
}
layout! { SamplerCreateInfo, 80, 8, tag 31;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    mag_filter: u32 = 20,
    min_filter: u32 = 24,
    mipmap_mode: u32 = 28,
    address_mode_u: u32 = 32,
    address_mode_v: u32 = 36,
    address_mode_w: u32 = 40,
    mip_lod_bias: f32 = 44,
    anisotropy_enable: u32 = 48,
    max_anisotropy: f32 = 52,
    compare_enable: u32 = 56,
    compare_op: u32 = 60,
    min_lod: f32 = 64,
    max_lod: f32 = 68,
    border_color: u32 = 72,
    unnormalized_coordinates: u32 = 76,
}
