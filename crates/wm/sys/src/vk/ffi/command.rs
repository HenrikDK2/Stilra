use super::structure_type::*;
use super::*;

layout! {
    #[s_type(VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO)]
    struct CommandPoolCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        queue_family_index: u32 = 20,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO)]
    struct CommandBufferAllocateInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        command_pool: Handle = 16,
        level: u32 = 24,
        command_buffer_count: u32 = 28,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO)]
    struct CommandBufferBeginInfo(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
        p_inheritance_info: *const std::ffi::c_void = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_SUBMIT_INFO)]
    struct SubmitInfo(size 72, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        wait_semaphore_count: u32 = 16,
        p_wait_semaphores: *const Handle = 24,
        p_wait_dst_stage_mask: *const u32 = 32,
        command_buffer_count: u32 = 40,
        p_command_buffers: *const Handle = 48,
        signal_semaphore_count: u32 = 56,
        p_signal_semaphores: *const Handle = 64,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_FENCE_CREATE_INFO)]
    struct FenceCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO)]
    struct SemaphoreCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        flags: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXPORT_SEMAPHORE_CREATE_INFO)]
    struct ExportSemaphoreCreateInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_types: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_SEMAPHORE_GET_FD_INFO_KHR)]
    struct SemaphoreGetFdInfoKHR(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        semaphore: Handle = 16,
        handle_type: u32 = 24,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_INFO)]
    struct PhysicalDeviceExternalSemaphoreInfo(size 24, align 8) {
        s_type: u32 = 0,
        p_next: *const std::ffi::c_void = 8,
        handle_type: u32 = 16,
    }
}

layout! {
    #[s_type(VK_STRUCTURE_TYPE_EXTERNAL_SEMAPHORE_PROPERTIES)]
    struct ExternalSemaphoreProperties(size 32, align 8) {
        s_type: u32 = 0,
        p_next: *mut std::ffi::c_void = 8,
        export_from_imported_handle_types: u32 = 16,
        compatible_handle_types: u32 = 20,
        external_semaphore_features: u32 = 24,
    }
}
