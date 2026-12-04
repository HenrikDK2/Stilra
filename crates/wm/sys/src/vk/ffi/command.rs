use super::*;
layout! { CommandPoolCreateInfo, 24, 8, tag 39;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    queue_family_index: u32 = 20,
}
layout! { CommandBufferAllocateInfo, 32, 8, tag 40;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    command_pool: Handle = 16,
    level: u32 = 24,
    command_buffer_count: u32 = 28,
}
layout! { CommandBufferBeginInfo, 32, 8, tag 42;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    p_inheritance_info: *const std::ffi::c_void = 24,
}
layout! { SubmitInfo, 72, 8, tag 4;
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
layout! { FenceCreateInfo, 24, 8, tag 8;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
}
layout! { SemaphoreCreateInfo, 24, 8, tag 9;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
}
layout! { ExportSemaphoreCreateInfo, 24, 8, tag 1000077000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_types: u32 = 16,
}
layout! { SemaphoreGetFdInfoKHR, 32, 8, tag 1000079001;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    semaphore: Handle = 16,
    handle_type: u32 = 24,
}
layout! { PhysicalDeviceExternalSemaphoreInfo, 24, 8, tag 1000076000;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    handle_type: u32 = 16,
}
layout! { ExternalSemaphoreProperties, 32, 8, tag 1000076001;
    s_type: u32 = 0,
    p_next: *mut std::ffi::c_void = 8,
    export_from_imported_handle_types: u32 = 16,
    compatible_handle_types: u32 = 20,
    external_semaphore_features: u32 = 24,
}
