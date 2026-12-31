//! Memory for an imported client dma-buf: every compatible type, host-visible first.
use super::ffi::*;
use super::shm_source::{ShmFailure, vk_errno};
use super::{QuadPipelines, check};
use std::io::Error;
use std::ptr::{null, null_mut};
use stilra_sys_dmabuf::shm_route::{Cause, Step};
use stilra_sys_vulkan_memory::import_order::import_order;

/// `EINVAL`: no memory type fits.
const EINVAL: i32 = 22;

/// Imports the dma-buf of `chain` as memory, trying every compatible type in
/// [`import_order`] and returning the failure of the last one.
pub(crate) fn allocate_imported(
    graphics: &QuadPipelines,
    requirements: MemoryRequirements,
    chain: *const std::ffi::c_void,
) -> Result<Handle, ShmFailure> {
    let device = &graphics.device();
    let mut properties = PhysicalDeviceMemoryProperties::default();

    // SAFETY: the physical device belongs to this instance, and `properties`
    // has the Vulkan layout.
    unsafe { (device.instance().functions().memory)(device.physical(), &mut properties) };

    let count = properties.memory_type_count as usize;
    let flags: Vec<u32> = properties.memory_types[..count]
        .iter()
        .map(|kind| kind.property_flags)
        .collect();
    let tries = import_order(requirements.memory_type_bits, &flags);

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
            (graphics.functions().allocate_memory)(device.device(), &info, null(), &mut memory)
        };

        match check(code, "vkAllocateMemory") {
            Ok(()) => {
                super::alloc_tag::record(memory, super::Category::ShmUpload, &requirements);
                if graphics.instrumented() {
                    stilra_sys_vulkan_pipelines::sim_counters::shm_import(requirements.size);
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
