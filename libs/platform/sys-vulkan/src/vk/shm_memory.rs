//! Memory for an imported client dma-buf: every compatible type, host-visible first.
use super::ffi::*;
use super::shm_source::{ShmFailure, vk_errno};
use super::{QuadPipelines, check};
use std::io::Error;
use std::ptr::{null, null_mut};
use stilra_sys_dmabuf::shm_route::{Cause, Step};

/// `VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT`.
const DEVICE_LOCAL: u32 = 0x1;
/// `VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT`.
const HOST_VISIBLE: u32 = 0x2;
/// `EINVAL`: no memory type fits.
const EINVAL: i32 = 22;

/// Indices of the types in `bits` (`flags` are the property flags per type) in the
/// order an imported system-memory dma-buf is tried: host-visible types that are not
/// device-local (GTT) first, other host-visible types next, device-local ones last.
/// Types of one rank keep their index order.
pub(super) fn import_order(bits: u32, flags: &[u32]) -> Vec<u32> {
    let rank = |index: u32| {
        let flags = flags[index as usize];

        match (flags & HOST_VISIBLE != 0, flags & DEVICE_LOCAL != 0) {
            (true, false) => 0,
            (true, true) => 1,
            _ => 2,
        }
    };
    let mut order: Vec<u32> = (0..flags.len() as u32)
        .filter(|index| bits & (1 << index) != 0)
        .collect();

    // perf-ok: stable order matters (ties keep index order)
    order.sort_by_key(|index| rank(*index));

    order
}

impl QuadPipelines {
    /// Imports the dma-buf of `chain` as memory. Without `shm-import-retry` only the
    /// first allowed type is tried, as before; with it every compatible type is, in
    /// [`import_order`], and the failure of the last one is returned.
    pub(super) fn allocate_imported(
        &self,
        requirements: MemoryRequirements,
        chain: *const std::ffi::c_void,
    ) -> Result<Handle, ShmFailure> {
        let device = &self.device;
        let mut properties = PhysicalDeviceMemoryProperties::default();

        // SAFETY: the physical device belongs to this instance, and `properties`
        // has the Vulkan layout.
        unsafe { (device.instance.functions.memory)(device.physical, &mut properties) };

        let count = properties.memory_type_count as usize;
        let flags: Vec<u32> = properties.memory_types[..count]
            .iter()
            .map(|kind| kind.property_flags)
            .collect();
        let mut tries = import_order(requirements.memory_type_bits, &flags);

        // opt-switch: owner=lead since=2026-12-16
        if !stilra_sys::opt!("shm-import-retry") {
            tries.sort_unstable();
            tries.truncate(1);
        } else {
            stilra_sys::opt_active!("shm-import-retry");
        }

        let mut failure = ShmFailure {
            cause: Cause::new(Step::MemoryType, EINVAL),
            error: Error::other("no compatible Vulkan graphics memory type"),
        };

        for index in tries {
            let info = MemoryAllocateInfo {
                p_next: chain,
                allocation_size: requirements.size,
                memory_type_index: index,
                ..Default::default()
            };
            let mut memory = null_mut();

            // SAFETY: callers supply a live allocation chain. Size and type match the resource.
            let code = unsafe {
                (self.functions.allocate_memory)(device.device, &info, null(), &mut memory)
            };

            match check(code, "vkAllocateMemory") {
                Ok(()) => {
                    super::alloc_tag::record(memory, super::Category::ShmUpload, &requirements);
                    if super::sim_counters::should_instrument(device.is_lavapipe()) {
                        super::sim_counters::shm_import(requirements.size);
                    }
                    return Ok(memory);
                }
                Err(error) => {
                    failure = ShmFailure {
                        cause: Cause::new(Step::Allocate, vk_errno(code)),
                        error,
                    }
                }
            }
        }

        Err(failure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VRAM: u32 = DEVICE_LOCAL;
    const GTT: u32 = HOST_VISIBLE | 0x4;
    const BAR: u32 = DEVICE_LOCAL | HOST_VISIBLE;

    #[test]
    fn imported_fds_try_system_memory_before_vram() {
        // A RADV layout: VRAM, GTT, visible VRAM.
        let flags = [VRAM, GTT, BAR];

        assert_eq!(import_order(0b111, &flags), [1, 2, 0]);
        assert_eq!(import_order(0b101, &flags), [2, 0]);
        assert_eq!(import_order(0b001, &flags), [0]);
        assert!(import_order(0, &flags).is_empty());
    }

    #[test]
    fn types_of_one_rank_keep_index_order() {
        let flags = [GTT, VRAM, GTT, VRAM];

        assert_eq!(import_order(0b1111, &flags), [0, 2, 1, 3]);
    }
}
