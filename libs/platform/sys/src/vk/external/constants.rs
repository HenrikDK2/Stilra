//! Vulkan and DRM enum and flag values used by external copies.
//!
//! Names and values follow `vulkan_core.h` and `drm_fourcc.h`. Values only the
//! flow-test image producer uses share its `cfg`.

/// `VK_TRUE`.
pub(super) const VK_TRUE: u32 = 1;

/// `VK_QUEUE_FAMILY_IGNORED`: no queue family ownership transfer.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_QUEUE_FAMILY_IGNORED: u32 = u32::MAX;

/// `VK_QUEUE_FAMILY_FOREIGN_EXT`: owned by an external producer or consumer.
pub(super) const VK_QUEUE_FAMILY_FOREIGN_EXT: u32 = u32::MAX - 2;

/// `VK_FORMAT_B8G8R8A8_UNORM`, the Vulkan view of DRM `AR24`/`XR24`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_FORMAT_B8G8R8A8_UNORM: u32 = 44;

/// Bytes per pixel of packed 8-bit RGB formats.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const PACKED_RGB_BYTES_PER_PIXEL: usize = 4;

/// Most memory planes a DRM format modifier can describe.
pub(super) const MAX_MODIFIER_PLANES: usize = 4;

/// `DRM_FORMAT_MOD_LINEAR`: rows laid out contiguously at the plane stride.
pub(super) const DRM_FORMAT_MOD_LINEAR: u64 = 0;

/// `VK_IMAGE_TYPE_2D`.
pub(super) const VK_IMAGE_TYPE_2D: u32 = 1;

/// `VK_SAMPLE_COUNT_1_BIT`.
pub(super) const VK_SAMPLE_COUNT_1_BIT: u32 = 1;

/// `VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT`.
pub(super) const VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT: u32 = 1_000_158_000;

/// `VK_IMAGE_USAGE_TRANSFER_SRC_BIT`.
pub(super) const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x1;

/// `VK_IMAGE_USAGE_TRANSFER_DST_BIT`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 0x1;

/// `VK_BUFFER_USAGE_TRANSFER_DST_BIT`.
pub(super) const VK_BUFFER_USAGE_TRANSFER_DST_BIT: u32 = 0x2;

/// `VK_IMAGE_ASPECT_COLOR_BIT`.
pub(super) const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x1;

/// `VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT`; plane `n` is this bit shifted left by `n`.
pub(super) const VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT: u32 = 0x80;

/// `VK_IMAGE_LAYOUT_UNDEFINED`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;

/// `VK_IMAGE_LAYOUT_GENERAL`, the layout foreign owners use.
pub(super) const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;

/// `VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL`.
pub(super) const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;

/// `VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;

/// `VK_ACCESS_NONE`.
pub(super) const VK_ACCESS_NONE: u32 = 0;

/// `VK_ACCESS_TRANSFER_READ_BIT`.
pub(super) const VK_ACCESS_TRANSFER_READ_BIT: u32 = 0x800;

/// `VK_ACCESS_TRANSFER_WRITE_BIT`.
pub(super) const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x1000;

/// `VK_ACCESS_HOST_READ_BIT`.
pub(super) const VK_ACCESS_HOST_READ_BIT: u32 = 0x2000;

/// `VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT`.
pub(super) const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x1;

/// `VK_PIPELINE_STAGE_TRANSFER_BIT`.
pub(super) const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x1000;

/// `VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT: u32 = 0x2000;

/// `VK_PIPELINE_STAGE_HOST_BIT`.
pub(super) const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x4000;

/// `VK_PIPELINE_STAGE_ALL_COMMANDS_BIT`.
pub(super) const VK_PIPELINE_STAGE_ALL_COMMANDS_BIT: u32 = 0x10000;

/// `VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT`.
pub(super) const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 0x2;

/// `VK_MEMORY_PROPERTY_HOST_COHERENT_BIT`.
pub(super) const VK_MEMORY_PROPERTY_HOST_COHERENT_BIT: u32 = 0x4;

/// `VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT: u32 = 0x2;

/// `VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT`.
pub(super) const VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT: u32 = 0x4;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`.
pub(super) const VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT: u32 = 0x80;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT`.
pub(super) const VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT: u32 = 0x200;

/// `VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT`.
pub(super) const VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT: u32 = 0x10;

/// `VK_SEMAPHORE_IMPORT_TEMPORARY_BIT`.
pub(super) const VK_SEMAPHORE_IMPORT_TEMPORARY_BIT: u32 = 0x1;
