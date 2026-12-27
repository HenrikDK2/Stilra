//! Vulkan enum and flag values shared by more than one module.
//!
//! Names and values follow `vulkan_core.h`.

/// `VK_IMAGE_TYPE_2D` from vulkan_core.h.
pub(super) const VK_IMAGE_TYPE_2D: u32 = 1;

/// `VK_SAMPLE_COUNT_1_BIT` from vulkan_core.h.
pub(super) const VK_SAMPLE_COUNT_1_BIT: u32 = 1;

/// `VK_IMAGE_LAYOUT_UNDEFINED` from vulkan_core.h.
pub(super) const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;

/// `VK_IMAGE_LAYOUT_GENERAL` from vulkan_core.h.
pub(super) const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;

/// `VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL` from vulkan_core.h.
pub(super) const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;

/// `VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL` from vulkan_core.h.
pub(super) const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;

/// `VK_IMAGE_ASPECT_COLOR_BIT` from vulkan_core.h.
pub(super) const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x1;

/// `VK_ACCESS_SHADER_READ_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_SHADER_READ_BIT: u32 = 0x20;

/// `VK_ACCESS_TRANSFER_WRITE_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x1000;

/// `VK_ACCESS_HOST_READ_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_HOST_READ_BIT: u32 = 0x2000;

/// `VK_ACCESS_MEMORY_READ_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_MEMORY_READ_BIT: u32 = 0x8000;

/// `VK_ACCESS_MEMORY_WRITE_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_MEMORY_WRITE_BIT: u32 = 0x10000;

/// `VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x1;

/// `VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT: u32 = 0x80;

/// `VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT: u32 = 0x400;

/// `VK_PIPELINE_STAGE_TRANSFER_BIT` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x1000;

/// `VK_PIPELINE_STAGE_HOST_BIT` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x4000;

/// `VK_PIPELINE_STAGE_ALL_COMMANDS_BIT` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_ALL_COMMANDS_BIT: u32 = 0x10000;

/// `VK_QUEUE_FAMILY_IGNORED` from vulkan_core.h.
pub(super) const VK_QUEUE_FAMILY_IGNORED: u32 = u32::MAX;

/// `VK_IMAGE_USAGE_TRANSFER_SRC_BIT` from vulkan_core.h.
pub(super) const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x1;

/// `VK_IMAGE_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
pub(super) const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// `VK_IMAGE_USAGE_SAMPLED_BIT` from vulkan_core.h.
pub(super) const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x4;

/// `VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT` from vulkan_core.h.
pub(super) const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x10;

/// `VK_COMPONENT_SWIZZLE_IDENTITY` from vulkan_core.h.
pub(super) const VK_COMPONENT_SWIZZLE_IDENTITY: u32 = 0;

/// `VK_COMPONENT_SWIZZLE_ONE` from vulkan_core.h.
pub(super) const VK_COMPONENT_SWIZZLE_ONE: u32 = 2;

/// `VK_FORMAT_B8G8R8A8_UNORM` from vulkan_core.h.
pub(super) const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;

/// `VK_ACCESS_COLOR_ATTACHMENT_READ_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_COLOR_ATTACHMENT_READ_BIT: u32 = 0x80;

/// `VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x100;

/// `VK_NOT_READY` from vulkan_core.h.
pub(super) const VK_NOT_READY: i32 = 1;

/// `VK_ACCESS_TRANSFER_READ_BIT` from vulkan_core.h.
pub(super) const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_SUBPASS_CONTENTS_INLINE` from vulkan_core.h.
pub(super) const VK_SUBPASS_CONTENTS_INLINE: u32 = 0;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT` from vulkan_core.h.
pub(super) const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// `VK_FORMAT_A2R10G10B10_UNORM_PACK32` from vulkan_core.h.
pub(super) const VK_FORMAT_A2R10G10B10_UNORM_PACK32: u32 = 58;

/// `VK_FORMAT_A2B10G10R10_UNORM_PACK32` from vulkan_core.h; mandatory Vulkan 1.0 core for
/// color attachments, blending, linear sampling and transfers.
pub(super) const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 = 64;

/// `VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT` from vulkan_core.h.
pub(super) const VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT: u32 = 1_000_158_000;

/// `VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT` from vulkan_core.h.
pub(super) const VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT: u32 = 0x2;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT` from vulkan_core.h.
pub(super) const VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT: u32 = 0x200;

/// `VK_QUEUE_FAMILY_FOREIGN_EXT` from vulkan_core.h.
pub(super) const VK_QUEUE_FAMILY_FOREIGN_EXT: u32 = u32::MAX - 2;

/// `VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT` from vulkan_core.h.
pub(super) const VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT: u32 = 0x80;
