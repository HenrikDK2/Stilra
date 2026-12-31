use super::structure_type::*;

layout! {
    #[s_type(VK_STRUCTURE_TYPE_APPLICATION_INFO)]
    struct ApplicationInfo(size 48, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        p_application_name: *const i8 = 16,
        application_version: u32 = 24,
        p_engine_name: *const i8 = 32,
        engine_version: u32 = 40,
        api_version: u32 = 44,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO)]
    struct InstanceCreateInfo(size 64, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        p_application_info: *const ApplicationInfo = 24,
        enabled_layer_count: u32 = 32,
        pp_enabled_layer_names: *const *const i8 = 40,
        enabled_extension_count: u32 = 48,
        pp_enabled_extension_names: *const *const i8 = 56,
    }
}

layout! {
    struct ExtensionProperties(size 260, align 4) {
        extension_name: [u8; 256] = 0,
        spec_version: u32 = 256,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_DIRECT_DRIVER_LOADING_INFO_LUNARG)]
    struct DirectDriverLoadingInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        get_proc: Option<super::GetProc> = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_DIRECT_DRIVER_LOADING_LIST_LUNARG)]
    struct DirectDriverLoadingList(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        mode: u32 = 16,
        driver_count: u32 = 20,
        p_drivers: *const DirectDriverLoadingInfo = 24,
    }
}

layout! {
    struct PhysicalDeviceProperties(size 824, align 8) {
        api_version: u32 = 0,
        driver_version: u32 = 4,
        vendor_id: u32 = 8,
        device_id: u32 = 12,
        device_type: u32 = 16,
        device_name: [u8; 256] = 20,
        pipeline_cache_uuid: [u8; 16] = 276,
        // The remaining VkPhysicalDeviceLimits fields stay opaque.
        limits_before_timestamp: [u64; 53] = 296,
        timestamp_period: f32 = 720,
        limits_after_timestamp: [u32; 19] = 724,
        sparse_properties: [u32; 5] = 800,
    }
}

layout! {
    struct QueryPoolInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        query_type: u32 = 20,
        query_count: u32 = 24,
        pipeline_statistics: u32 = 28,
    }
}

layout! {
    struct CalibrationInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        time_domain: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2)]
    struct PhysicalDeviceProperties2(size 840, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        properties: PhysicalDeviceProperties = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRIVER_PROPERTIES)]
    struct PhysicalDeviceDriverProperties(size 536, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        driver_id: u32 = 16,
        driver_name: [u8; 256] = 20,
        driver_info: [u8; 256] = 276,
        conformance_version: [u8; 4] = 532,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRM_PROPERTIES_EXT)]
    struct PhysicalDeviceDrmPropertiesEXT(size 56, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        has_primary: u32 = 16,
        has_render: u32 = 20,
        primary_major: i64 = 24,
        primary_minor: i64 = 32,
        render_major: i64 = 40,
        render_minor: i64 = 48,
    }
}

layout! {
    struct QueueFamilyProperties(size 24, align 4) {
        queue_flags: u32 = 0,
        queue_count: u32 = 4,
        timestamp_valid_bits: u32 = 8,
        min_image_transfer_granularity: [u32; 3] = 12,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO)]
    struct DeviceQueueCreateInfo(size 40, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        queue_family_index: u32 = 20,
        queue_count: u32 = 24,
        p_queue_priorities: *const f32 = 32,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_DEVICE_QUEUE_GLOBAL_PRIORITY_CREATE_INFO)]
    struct DeviceQueueGlobalPriorityCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        global_priority: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO)]
    struct DeviceCreateInfo(size 72, align 8) {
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
}
