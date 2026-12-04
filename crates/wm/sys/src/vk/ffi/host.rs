use super::*;
layout! { ExternalMemoryBufferCreateInfo, 24, 8, tag 1000072000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_types: u32 = 16,
}
layout! { ImportMemoryHostPointerInfoEXT, 32, 8, tag 1000178000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_type: u32 = 16,
    p_host_pointer: *mut std::ffi::c_void = 24,
}
layout! { MemoryHostPointerPropertiesEXT, 24, 8, tag 1000178001;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    memory_type_bits: u32 = 16,
}
layout! { PhysicalDeviceExternalMemoryHostPropertiesEXT, 24, 8, tag 1000178002;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    min_imported_host_pointer_alignment: u64 = 16,
}
layout! { PhysicalDeviceExternalBufferInfo, 32, 8, tag 1000071002;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    usage: u32 = 20,
    handle_type: u32 = 24,
}
layout! { ExternalBufferProperties, 32, 8, tag 1000071003;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    external_memory_properties: ExternalMemoryProperties = 16,
}
