use super::structure_type::*;

layout! {
    #[s_type(VK_STRUCTURE_TYPE_FORMAT_PROPERTIES_2)]
    struct FormatProperties2(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        // `VkFormatProperties`: linear, optimal and buffer feature flags.
        format_properties: [u32; 3] = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_DRM_FORMAT_MODIFIER_PROPERTIES_LIST_EXT)]
    struct DrmFormatModifierPropertiesListEXT(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        drm_format_modifier_count: u32 = 16,
        p_drm_format_modifier_properties: *mut DrmFormatModifierPropertiesEXT = 24,
    }
}

layout! {
    struct DrmFormatModifierPropertiesEXT(size 16, align 8) {
        drm_format_modifier: u64 = 0,
        drm_format_modifier_plane_count: u32 = 8,
        drm_format_modifier_tiling_features: u32 = 12,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2)]
    struct PhysicalDeviceImageFormatInfo2(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        format: u32 = 16,
        image_type: u32 = 20,
        tiling: u32 = 24,
        usage: u32 = 28,
        flags: u32 = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_DRM_FORMAT_MODIFIER_INFO_EXT)]
    struct PhysicalDeviceImageDrmFormatModifierInfoEXT(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        drm_format_modifier: u64 = 16,
        sharing_mode: u32 = 24,
        queue_family_index_count: u32 = 28,
        p_queue_family_indices: *const u32 = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_IMAGE_FORMAT_INFO)]
    struct PhysicalDeviceExternalImageFormatInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_type: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2)]
    struct ImageFormatProperties2(size 48, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        image_format_properties: ImageFormatProperties = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXTERNAL_IMAGE_FORMAT_PROPERTIES)]
    struct ExternalImageFormatProperties(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        external_memory_properties: ExternalMemoryProperties = 16,
    }
}

layout! {
    struct ExternalMemoryProperties(size 12, align 4) {
        external_memory_features: u32 = 0,
        export_from_imported_handle_types: u32 = 4,
        compatible_handle_types: u32 = 8,
    }
}

layout! {
    struct ImageFormatProperties(size 32, align 8) {
        max_extent: super::Extent3D = 0,
        max_mip_levels: u32 = 12,
        max_array_layers: u32 = 16,
        sample_counts: u32 = 20,
        max_resource_size: u64 = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMAGE_DRM_FORMAT_MODIFIER_PROPERTIES_EXT)]
    struct ImageDrmFormatModifierPropertiesEXT(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        drm_format_modifier: u64 = 16,
    }
}
