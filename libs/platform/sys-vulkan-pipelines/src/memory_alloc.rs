//! Device memory for the graphics resources of a `QuadPipelines` device.
use super::ffi::*;
use super::{Category, QuadPipelines, alloc_tag, check};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};

impl QuadPipelines {
    /// Allocates memory of the first type allowed by `requirements` whose
    /// property flags include all of `flags`. `chain` is the `p_next` chain.
    ///
    /// # Safety
    ///
    /// `requirements` must come from this device and `chain` must be null or a valid
    /// `VkMemoryAllocateInfo` extension chain that lives through the call.
    pub unsafe fn allocate_memory(
        &self,
        requirements: MemoryRequirements,
        flags: u32,
        chain: *const std::ffi::c_void,
        category: Category,
    ) -> Result<Handle> {
        // SAFETY: upheld by the caller.
        unsafe { self.allocate_memory_preferred(requirements, flags, flags, chain, category) }
    }

    /// Pick the first compatible type with the preferred flags, then try the required flags.
    ///
    /// # Safety
    ///
    /// As [`Self::allocate_memory`].
    pub unsafe fn allocate_memory_preferred(
        &self,
        requirements: MemoryRequirements,
        required: u32,
        preferred: u32,
        chain: *const std::ffi::c_void,
        category: Category,
    ) -> Result<Handle> {
        let device = &self.device;
        let mut properties = PhysicalDeviceMemoryProperties::default();

        // SAFETY: the physical device belongs to this instance, and `properties`
        // has the Vulkan layout.
        unsafe { (device.instance().functions().memory)(device.physical(), &mut properties) };

        let compatible_type = |flags| {
            (0..properties.memory_type_count).find(|index| {
                let allowed = requirements.memory_type_bits & (1 << index) != 0;
                let type_flags = properties.memory_types[*index as usize].property_flags;
                allowed && type_flags & flags == flags
            })
        };

        let index = compatible_type(preferred)
            .or_else(|| compatible_type(required))
            .ok_or_else(|| Error::other("no compatible Vulkan graphics memory type"))?;

        let info = MemoryAllocateInfo {
            p_next: chain,
            allocation_size: requirements.size,
            memory_type_index: index,
            ..Default::default()
        };

        let mut memory = null_mut();

        // SAFETY: callers supply a live allocation chain. Size and type match the resource.
        unsafe {
            check(
                (self.functions.allocate_memory)(device.device(), &info, null(), &mut memory),
                "vkAllocateMemory",
            )?
        };

        alloc_tag::record(memory, category, &requirements);
        Ok(memory)
    }
}
