use super::structure_type::*;
use super::*;

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_BUFFER_CREATE_INFO)]
    struct ExternalMemoryBufferCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_types: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_IMPORT_MEMORY_HOST_POINTER_INFO_EXT)]
    struct ImportMemoryHostPointerInfoEXT(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_type: u32 = 16,
        p_host_pointer: *mut std::ffi::c_void = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_MEMORY_HOST_POINTER_PROPERTIES_EXT)]
    struct MemoryHostPointerPropertiesEXT(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        memory_type_bits: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_MEMORY_HOST_PROPERTIES_EXT)]
    struct PhysicalDeviceExternalMemoryHostPropertiesEXT(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        min_imported_host_pointer_alignment: u64 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_BUFFER_INFO)]
    struct PhysicalDeviceExternalBufferInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        usage: u32 = 20,
        handle_type: u32 = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXTERNAL_BUFFER_PROPERTIES)]
    struct ExternalBufferProperties(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        external_memory_properties: ExternalMemoryProperties = 16,
    }
}
