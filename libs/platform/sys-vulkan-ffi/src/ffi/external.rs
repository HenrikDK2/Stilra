use super::structure_type::*;
use super::*;

const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2: u32 = 1_000_059_006;
const VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_BUDGET_PROPERTIES_EXT: u32 = 1_000_237_000;

layout! {
    struct Extent3D(size 12, align 4) {
        width: u32 = 0,
        height: u32 = 4,
        depth: u32 = 8,
    }
}

layout! {
    struct Offset3D(size 12, align 4) {
        x: i32 = 0,
        y: i32 = 4,
        z: i32 = 8,
    }
}

layout! {
    struct ImageSubresourceLayers(size 16, align 4) {
        aspect_mask: u32 = 0,
        mip_level: u32 = 4,
        base_array_layer: u32 = 8,
        layer_count: u32 = 12,
    }
}

layout! {
    struct ImageSubresourceRange(size 20, align 4) {
        aspect_mask: u32 = 0,
        base_mip_level: u32 = 4,
        level_count: u32 = 8,
        base_array_layer: u32 = 12,
        layer_count: u32 = 16,
    }
}

layout! {
    struct BufferImageCopy(size 56, align 8) {
        buffer_offset: u64 = 0,
        buffer_row_length: u32 = 8,
        buffer_image_height: u32 = 12,
        image_subresource: ImageSubresourceLayers = 16,
        image_offset: Offset3D = 32,
        image_extent: Extent3D = 44,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER)]
    struct ImageMemoryBarrier(size 72, align 8) {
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
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_MEMORY_BARRIER)]
    struct MemoryBarrier(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        src_access_mask: u32 = 16,
        dst_access_mask: u32 = 20,
    }
}

layout! {
    struct SubresourceLayout(size 40, align 8) {
        offset: u64 = 0,
        size: u64 = 8,
        row_pitch: u64 = 16,
        array_pitch: u64 = 24,
        depth_pitch: u64 = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMAGE_DRM_FORMAT_MODIFIER_EXPLICIT_CREATE_INFO_EXT)]
    struct ImageDrmFormatModifierExplicitCreateInfoEXT(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        drm_format_modifier: u64 = 16,
        drm_format_modifier_plane_count: u32 = 24,
        p_plane_layouts: *const SubresourceLayout = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO)]
    struct ExternalMemoryImageCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_types: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO)]
    struct ImageCreateInfo(size 88, align 8) {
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
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO)]
    struct BufferCreateInfo(size 56, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        size: u64 = 24,
        usage: u32 = 32,
        sharing_mode: u32 = 36,
        queue_family_index_count: u32 = 40,
        p_queue_family_indices: *const u32 = 48,
    }
}

layout! {
    struct MemoryRequirements(size 24, align 8) {
        size: u64 = 0,
        alignment: u64 = 8,
        memory_type_bits: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_MEMORY_FD_PROPERTIES_KHR)]
    struct MemoryFdPropertiesKHR(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        memory_type_bits: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMPORT_MEMORY_FD_INFO_KHR)]
    struct ImportMemoryFdInfoKHR(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_type: u32 = 16,
        fd: i32 = 20,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_MEMORY_DEDICATED_ALLOCATE_INFO)]
    struct MemoryDedicatedAllocateInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        image: Handle = 16,
        buffer: Handle = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO)]
    struct MemoryAllocateInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        allocation_size: u64 = 16,
        memory_type_index: u32 = 24,
    }
}

layout! {
    struct MemoryType(size 8, align 4) {
        property_flags: u32 = 0,
        heap_index: u32 = 4,
    }
}

layout! {
    struct MemoryHeap(size 16, align 8) {
        size: u64 = 0,
        flags: u32 = 8,
    }
}

layout! {
    struct PhysicalDeviceMemoryProperties(size 520, align 8) {
        memory_type_count: u32 = 0,
        memory_types: [MemoryType; 32] = 4,
        memory_heap_count: u32 = 260,
        memory_heaps: [MemoryHeap; 16] = 264,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2)]
    struct PhysicalDeviceMemoryProperties2(size 536, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        properties: PhysicalDeviceMemoryProperties = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_BUDGET_PROPERTIES_EXT)]
    struct PhysicalDeviceMemoryBudgetProperties(size 272, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        budget: [u64; 16] = 16,
        usage: [u64; 16] = 144,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMPORT_SEMAPHORE_FD_INFO_KHR)]
    struct ImportSemaphoreFdInfoKHR(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        semaphore: Handle = 16,
        flags: u32 = 24,
        handle_type: u32 = 28,
        fd: i32 = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMAGE_DRM_FORMAT_MODIFIER_LIST_CREATE_INFO_EXT)]
    struct ImageDrmFormatModifierListCreateInfoEXT(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        drm_format_modifier_count: u32 = 16,
        p_drm_format_modifiers: *const u64 = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXPORT_MEMORY_ALLOCATE_INFO)]
    struct ExportMemoryAllocateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_types: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_MEMORY_GET_FD_INFO_KHR)]
    struct MemoryGetFdInfoKHR(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        memory: Handle = 16,
        handle_type: u32 = 24,
    }
}

layout! {
    struct ImageSubresource(size 12, align 4) {
        aspect_mask: u32 = 0,
        mip_level: u32 = 4,
        array_layer: u32 = 8,
    }
}
