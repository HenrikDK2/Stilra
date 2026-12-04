layout! { FormatProperties2, 32, 8, tag 1000059002;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    format_properties: [u32; 3] = 16,
}
layout! { DrmFormatModifierPropertiesListEXT, 32, 8, tag 1000158000;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    drm_format_modifier_count: u32 = 16,
    p_drm_format_modifier_properties: *mut DrmFormatModifierPropertiesEXT = 24,
}
layout! { DrmFormatModifierPropertiesEXT, 16, 8;
    drm_format_modifier: u64 = 0,
    drm_format_modifier_plane_count: u32 = 8,
    drm_format_modifier_tiling_features: u32 = 12,
}
layout! { PhysicalDeviceImageFormatInfo2, 40, 8, tag 1000059004;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    format: u32 = 16,
    image_type: u32 = 20,
    tiling: u32 = 24,
    usage: u32 = 28,
    flags: u32 = 32,
}
layout! { PhysicalDeviceImageDrmFormatModifierInfoEXT, 40, 8, tag 1000158002;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    drm_format_modifier: u64 = 16,
    sharing_mode: u32 = 24,
    queue_family_index_count: u32 = 28,
    p_queue_family_indices: *const u32 = 32,
}
layout! { PhysicalDeviceExternalImageFormatInfo, 24, 8, tag 1000071000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_type: u32 = 16,
}
layout! { ImageFormatProperties2, 48, 8, tag 1000059003;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    image_format_properties: ImageFormatProperties = 16,
}
layout! { ExternalImageFormatProperties, 32, 8, tag 1000071001;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    external_memory_properties: ExternalMemoryProperties = 16,
}
layout! { ExternalMemoryProperties, 12, 4;
    external_memory_features: u32 = 0,
    export_from_imported_handle_types: u32 = 4,
    compatible_handle_types: u32 = 8,
}
layout! { ImageFormatProperties, 32, 8;
    max_extent: super::Extent3D = 0,
    max_mip_levels: u32 = 12,
    max_array_layers: u32 = 16,
    sample_counts: u32 = 20,
    max_resource_size: u64 = 24,
}
