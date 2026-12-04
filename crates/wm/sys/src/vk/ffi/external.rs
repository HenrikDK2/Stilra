use super::*;
layout! { Extent3D, 12, 4;
    width: u32 = 0,
    height: u32 = 4,
    depth: u32 = 8,
}
layout! { Offset3D, 12, 4;
    x: i32 = 0,
    y: i32 = 4,
    z: i32 = 8,
}
layout! { ImageSubresourceLayers, 16, 4;
    aspect_mask: u32 = 0,
    mip_level: u32 = 4,
    base_array_layer: u32 = 8,
    layer_count: u32 = 12,
}
layout! { ImageSubresourceRange, 20, 4;
    aspect_mask: u32 = 0,
    base_mip_level: u32 = 4,
    level_count: u32 = 8,
    base_array_layer: u32 = 12,
    layer_count: u32 = 16,
}
layout! { BufferImageCopy, 56, 8;
    buffer_offset: u64 = 0,
    buffer_row_length: u32 = 8,
    buffer_image_height: u32 = 12,
    image_subresource: ImageSubresourceLayers = 16,
    image_offset: Offset3D = 32,
    image_extent: Extent3D = 44,
}
layout! { ImageMemoryBarrier, 72, 8, tag 45;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    src_access_mask: u32 = 16,
    dst_access_mask: u32 = 20,
    old_layout: u32 = 24,
    new_layout: u32 = 28,
    src_queue_family_index: u32 = 32,
    dst_queue_family_index: u32 = 36,
    image: Handle = 40,
    subresource_range: ImageSubresourceRange = 48,
}
layout! { MemoryBarrier, 24, 8, tag 46;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    src_access_mask: u32 = 16,
    dst_access_mask: u32 = 20,
}
layout! { SubresourceLayout, 40, 8;
    offset: u64 = 0,
    size: u64 = 8,
    row_pitch: u64 = 16,
    array_pitch: u64 = 24,
    depth_pitch: u64 = 32,
}
layout! { ImageDrmFormatModifierExplicitCreateInfoEXT, 40, 8, tag 1000158004;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    drm_format_modifier: u64 = 16,
    drm_format_modifier_plane_count: u32 = 24,
    p_plane_layouts: *const SubresourceLayout = 32,
}
layout! { ExternalMemoryImageCreateInfo, 24, 8, tag 1000072001;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_types: u32 = 16,
}
layout! { ImageCreateInfo, 88, 8, tag 14;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    image_type: u32 = 20,
    format: u32 = 24,
    extent: Extent3D = 28,
    mip_levels: u32 = 40,
    array_layers: u32 = 44,
    samples: u32 = 48,
    tiling: u32 = 52,
    usage: u32 = 56,
    sharing_mode: u32 = 60,
    queue_family_index_count: u32 = 64,
    p_queue_family_indices: *const u32 = 72,
    initial_layout: u32 = 80,
}
layout! { BufferCreateInfo, 56, 8, tag 12;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    size: u64 = 24,
    usage: u32 = 32,
    sharing_mode: u32 = 36,
    queue_family_index_count: u32 = 40,
    p_queue_family_indices: *const u32 = 48,
}
layout! { MemoryRequirements, 24, 8;
    size: u64 = 0,
    alignment: u64 = 8,
    memory_type_bits: u32 = 16,
}
layout! { MemoryFdPropertiesKHR, 24, 8, tag 1000074001;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    memory_type_bits: u32 = 16,
}
layout! { ImportMemoryFdInfoKHR, 24, 8, tag 1000074000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_type: u32 = 16,
    fd: i32 = 20,
}
layout! { MemoryDedicatedAllocateInfo, 32, 8, tag 1000127001;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    image: Handle = 16,
    buffer: Handle = 24,
}
layout! { MemoryAllocateInfo, 32, 8, tag 5;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    allocation_size: u64 = 16,
    memory_type_index: u32 = 24,
}
layout! { MemoryType, 8, 4;
    property_flags: u32 = 0,
    heap_index: u32 = 4,
}
layout! { MemoryHeap, 16, 8;
    size: u64 = 0,
    flags: u32 = 8,
}
layout! { PhysicalDeviceMemoryProperties, 520, 8;
    memory_type_count: u32 = 0,
    memory_types: [MemoryType; 32] = 4,
    memory_heap_count: u32 = 260,
    memory_heaps: [MemoryHeap; 16] = 264,
}
layout! { ImportSemaphoreFdInfoKHR, 40, 8, tag 1000079000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    semaphore: Handle = 16,
    flags: u32 = 24,
    handle_type: u32 = 28,
    fd: i32 = 32,
}
#[cfg(any(test, feature = "flow-client"))]
layout! { ImageDrmFormatModifierListCreateInfoEXT, 32, 8, tag 1000158003;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    drm_format_modifier_count: u32 = 16,
    p_drm_format_modifiers: *const u64 = 24,
}
#[cfg(any(test, feature = "flow-client"))]
layout! { ExportMemoryAllocateInfo, 24, 8, tag 1000072002;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_types: u32 = 16,
}
#[cfg(any(test, feature = "flow-client"))]
layout! { MemoryGetFdInfoKHR, 32, 8, tag 1000074002;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    memory: Handle = 16,
    handle_type: u32 = 24,
}
#[cfg(any(test, feature = "flow-client"))]
layout! { ImageSubresource, 12, 4;
    aspect_mask: u32 = 0,
    mip_level: u32 = 4,
    array_layer: u32 = 8,
}
