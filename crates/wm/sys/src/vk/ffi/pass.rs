use super::*;
layout! { AttachmentDescription, 36, 4;
    flags: u32 = 0,
    format: u32 = 4,
    samples: u32 = 8,
    load_op: u32 = 12,
    store_op: u32 = 16,
    stencil_load_op: u32 = 20,
    stencil_store_op: u32 = 24,
    initial_layout: u32 = 28,
    final_layout: u32 = 32,
}
layout! { AttachmentReference, 8, 4;
    attachment: u32 = 0,
    layout: u32 = 4,
}
layout! { SubpassDescription, 72, 8;
    flags: u32 = 0,
    pipeline_bind_point: u32 = 4,
    input_attachment_count: u32 = 8,
    p_input_attachments: *const AttachmentReference = 16,
    color_attachment_count: u32 = 24,
    p_color_attachments: *const AttachmentReference = 32,
    p_resolve_attachments: *const AttachmentReference = 40,
    p_depth_stencil_attachment: *const AttachmentReference = 48,
    preserve_attachment_count: u32 = 56,
    p_preserve_attachments: *const u32 = 64,
}
layout! { RenderPassCreateInfo, 64, 8, tag 38;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    attachment_count: u32 = 20,
    p_attachments: *const AttachmentDescription = 24,
    subpass_count: u32 = 32,
    p_subpasses: *const SubpassDescription = 40,
    dependency_count: u32 = 48,
    p_dependencies: *const std::ffi::c_void = 56,
}
layout! { Extent2D, 8, 4;
    width: u32 = 0,
    height: u32 = 4,
}
layout! { Offset2D, 8, 4;
    x: i32 = 0,
    y: i32 = 4,
}
layout! { Rect2D, 16, 4;
    offset: Offset2D = 0,
    extent: Extent2D = 8,
}
layout! { Viewport, 24, 4;
    x: f32 = 0,
    y: f32 = 4,
    width: f32 = 8,
    height: f32 = 12,
    min_depth: f32 = 16,
    max_depth: f32 = 20,
}
layout! { FramebufferCreateInfo, 64, 8, tag 37;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    flags: u32 = 16,
    render_pass: Handle = 24,
    attachment_count: u32 = 32,
    p_attachments: *const Handle = 40,
    width: u32 = 48,
    height: u32 = 52,
    layers: u32 = 56,
}
layout! { RenderPassBeginInfo, 64, 8, tag 43;
    s_type: u32 = 0,
    p_next: *const std::ffi::c_void = 8,
    render_pass: Handle = 16,
    framebuffer: Handle = 24,
    render_area: Rect2D = 32,
    clear_value_count: u32 = 48,
    p_clear_values: *const std::ffi::c_void = 56,
}
