//! Vulkan and DRM enum and flag values used by external copies.
//!
//! Names and values follow `vulkan_core.h` and `drm_fourcc.h`. Values only the
//! flow-test image producer uses share its `cfg`.

/// `VK_TRUE`.
pub(super) const VK_TRUE: u32 = 1;

/// Bytes per pixel of packed 8-bit RGB formats.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const PACKED_RGB_BYTES_PER_PIXEL: usize = 4;

/// Most memory planes a DRM format modifier can describe.
pub(super) const MAX_MODIFIER_PLANES: usize = 4;

/// `DRM_FORMAT_MOD_LINEAR`: rows laid out contiguously at the plane stride.
pub(super) const DRM_FORMAT_MOD_LINEAR: u64 = 0;

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_BUFFER_USAGE_TRANSFER_SRC_BIT: u32 = 0x1;

/// `VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL: u32 = 7;

/// `VK_ACCESS_NONE`.
pub(super) const VK_ACCESS_NONE: u32 = 0;

/// `VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT`.
pub(super) const VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT: u32 = 0x1;

/// `VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT`.
#[cfg(any(test, feature = "flow-client"))]
pub(super) const VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT: u32 = 0x2000;

/// `VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT`.
pub(super) const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 0x2;

/// `VK_MEMORY_PROPERTY_HOST_COHERENT_BIT`.
pub(super) const VK_MEMORY_PROPERTY_HOST_COHERENT_BIT: u32 = 0x4;

/// `VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT`.
pub(super) const VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT: u32 = 0x4;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`.
pub(super) const VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT: u32 = 0x80;

/// `VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT`.
pub(super) const VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_SYNC_FD_BIT: u32 = 0x10;

/// `VK_SEMAPHORE_IMPORT_TEMPORARY_BIT`.
pub(super) const VK_SEMAPHORE_IMPORT_TEMPORARY_BIT: u32 = 0x1;
