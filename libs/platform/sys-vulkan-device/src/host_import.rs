//! What the device demands of host memory it imports as a buffer.
use super::Device;
use super::ffi::*;
use std::io::{Error, Result};
use std::ptr::from_mut;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_HOST_ALLOCATION_BIT_EXT`.
pub const HOST_ALLOCATION: u32 = 0x80;
/// `VK_EXTERNAL_MEMORY_FEATURE_DEDICATED_ONLY_BIT`.
const DEDICATED_ONLY: u32 = 0x1;
/// `VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT`.
const IMPORTABLE: u32 = 0x4;

pub struct HostImportLimits {
    /// Minimum alignment of an imported host pointer.
    pub alignment: usize,
    /// The memory must be a dedicated allocation of its buffer.
    pub dedicated_only: bool,
}

impl Device {
    /// The limits for a buffer with `usage`, or an error when none can import host memory.
    /// Call only with `VK_EXT_external_memory_host` enabled.
    /// # Safety
    ///
    /// `usage` must be a valid, nonzero `VkBufferUsageFlags`.
    pub unsafe fn host_import_limits(&self, usage: u32) -> Result<HostImportLimits> {
        let query = PhysicalDeviceExternalBufferInfo {
            usage,
            handle_type: HOST_ALLOCATION,
            ..Default::default()
        };

        let mut caps = ExternalBufferProperties::default();
        let mut host = PhysicalDeviceExternalMemoryHostPropertiesEXT::default();
        let mut props = PhysicalDeviceProperties2 {
            p_next: from_mut(&mut host).cast(),
            ..Default::default()
        };

        // SAFETY: the physical device belongs to this instance; both output chains are live
        // writable storage.
        unsafe {
            (self.instance.functions().external_buffer)(self.physical, &query, &mut caps);
            (self.instance.functions().properties)(self.physical, &mut props);
        }

        let features = caps.external_memory_properties.external_memory_features;

        if features & IMPORTABLE == 0 {
            return Err(Error::other("host buffer import unsupported"));
        }

        Ok(HostImportLimits {
            alignment: host.min_imported_host_pointer_alignment as usize,
            dedicated_only: features & DEDICATED_ONLY != 0,
        })
    }
}
