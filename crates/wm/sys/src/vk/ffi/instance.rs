layout! { ApplicationInfo, 48, 8, tag 0;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    p_application_name: *const i8 = 16,
    application_version: u32 = 24,
    p_engine_name: *const i8 = 32,
    engine_version: u32 = 40,
    api_version: u32 = 44,
}
layout! { InstanceCreateInfo, 64, 8, tag 1;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    p_application_info: *const ApplicationInfo = 24,
    enabled_layer_count: u32 = 32,
    pp_enabled_layer_names: *const *const i8 = 40,
    enabled_extension_count: u32 = 48,
    pp_enabled_extension_names: *const *const i8 = 56,
}
layout! { ExtensionProperties, 260, 4;
    extension_name: [u8; 256] = 0,
    spec_version: u32 = 256,
}
layout! { PhysicalDeviceProperties, 824, 8;
    api_version: u32 = 0,
    driver_version: u32 = 4,
    vendor_id: u32 = 8,
    device_id: u32 = 12,
    device_type: u32 = 16,
    device_name: [u8; 256] = 20,
    pipeline_cache_uuid: [u8; 16] = 276,
    limits: [u64; 63] = 296,
    sparse_properties: [u32; 5] = 800,
}
layout! { PhysicalDeviceProperties2, 840, 8, tag 1000059001;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    properties: PhysicalDeviceProperties = 16,
}
layout! { PhysicalDeviceDriverProperties, 536, 8, tag 1000196000;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    driver_id: u32 = 16,
    driver_name: [u8; 256] = 20,
    driver_info: [u8; 256] = 276,
    conformance_version: [u8; 4] = 532,
}
layout! { PhysicalDeviceDrmPropertiesEXT, 56, 8, tag 1000353000;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    has_primary: u32 = 16,
    has_render: u32 = 20,
    primary_major: i64 = 24,
    primary_minor: i64 = 32,
    render_major: i64 = 40,
    render_minor: i64 = 48,
}
layout! { QueueFamilyProperties, 24, 4;
    queue_flags: u32 = 0,
    queue_count: u32 = 4,
    timestamp_valid_bits: u32 = 8,
    min_image_transfer_granularity: [u32; 3] = 12,
}
layout! { DeviceQueueCreateInfo, 40, 8, tag 2;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    queue_family_index: u32 = 20,
    queue_count: u32 = 24,
    p_queue_priorities: *const f32 = 32,
}
layout! { DeviceCreateInfo, 72, 8, tag 3;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    queue_create_info_count: u32 = 20,
    p_queue_create_infos: *const DeviceQueueCreateInfo = 24,
    enabled_layer_count: u32 = 32,
    pp_enabled_layer_names: *const *const i8 = 40,
    enabled_extension_count: u32 = 48,
    pp_enabled_extension_names: *const *const i8 = 56,
    p_enabled_features: *const std::ffi::c_void = 64,
}
