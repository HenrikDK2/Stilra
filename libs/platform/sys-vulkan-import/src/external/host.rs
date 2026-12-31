//! Host-pointer transfer buffers in private anonymous pages.
use super::*;
use crate::host_import::HOST_ALLOCATION;
use std::ffi::c_void;

use stilra_sys::syscall::{
    MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap, munmap,
};

unsafe extern "C" {
    fn getpagesize() -> i32;
}

/// The host reads transfer results without explicit cache maintenance.
const HOST_COHERENT_MEMORY: u32 =
    VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT;

/// Private anonymous pages backing a host-pointer import.
///
/// The mapping is over-allocated so that `pixels` can start at the device's
/// minimum imported host pointer alignment.
pub(super) struct Mapping {
    base: Handle,
    len: usize,
    /// First aligned byte inside the mapping; the imported region starts here.
    pub(super) pixels: *mut c_void,
}

impl Mapping {
    /// Map at least `size` bytes starting at a multiple of `alignment`, which
    /// is a multiple of `page_size`.
    pub(super) fn new(size: usize, alignment: usize, page_size: usize) -> Result<Self> {
        let len = size
            .checked_add(alignment - page_size)
            .filter(|n| *n <= isize::MAX as usize)
            .ok_or_else(|| Error::other("host mapping too large"))?;

        // SAFETY: request fresh private anonymous read/write pages; fd and offset are unused.
        let base = unsafe {
            mmap(
                null_mut(),
                len,
                PROT_READ | PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            )
        };

        if base.addr() == MAP_FAILED {
            return Err(Error::last_os_error());
        }

        stilra_sys::vma::name(base, len, c"stilra:vk-host-import");

        let pixels = base.map_addr(|addr| addr.next_multiple_of(alignment));

        Ok(Self { base, len, pixels })
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        stilra_sys::vma::unname(self.base);

        // SAFETY: the owner frees the imported memory first; this releases exactly
        // the region `new` mapped.
        unsafe {
            munmap(self.base, self.len);
        }
    }
}

impl Work {
    /// Create `buffer` with `usage`, backed by fresh host pages imported as
    /// coherent host-visible memory, and bind it.
    pub(super) fn host_buffer(&mut self, len: usize, usage: u32) -> Result<()> {
        // SAFETY: callers pass a constant transfer usage.
        let min_alignment = unsafe { self.dev.host_import_limits(usage) }?.alignment;
        let mut req = self.create_host_import_buffer(len, usage)?;

        // SAFETY: Linux getpagesize has no preconditions and returns a positive power of two.
        let page_size = unsafe { getpagesize() } as usize;
        let alignment = page_size.max(min_alignment);
        let size = (req.size as usize)
            .checked_next_multiple_of(alignment)
            .ok_or_else(|| Error::other("host allocation overflow"))?;
        let mapping = Mapping::new(size, alignment, page_size)?;

        let mut types = MemoryHostPointerPropertiesEXT::default();

        // SAFETY: the freshly mapped pointer satisfies the queried minimum alignment.
        unsafe {
            check(
                (self.functions.host_props)(
                    self.dev.device(),
                    HOST_ALLOCATION,
                    mapping.pixels,
                    &mut types,
                ),
                "vkGetMemoryHostPointerPropertiesEXT",
            )?;
        }

        let dedicated = MemoryDedicatedAllocateInfo {
            buffer: self.buffer,
            ..Default::default()
        };

        let import = ImportMemoryHostPointerInfoEXT {
            p_next: from_ref(&dedicated).cast(),
            handle_type: HOST_ALLOCATION,
            p_host_pointer: mapping.pixels,
            ..Default::default()
        };

        req.memory_type_bits &= types.memory_type_bits;
        req.size = size as u64;
        self.host = Some(mapping);
        self.buffer_mem = self.allocate(req, HOST_COHERENT_MEMORY, from_ref(&import).cast())?;

        // SAFETY: compatible coherent host-visible memory retained until buffer destruction.
        unsafe {
            check(
                (self.functions.bind_buffer)(self.dev.device(), self.buffer, self.buffer_mem, 0),
                "vkBindBufferMemory",
            )
        }
    }

    /// Create `buffer` for host allocation import and return its memory requirements.
    fn create_host_import_buffer(&mut self, len: usize, usage: u32) -> Result<MemoryRequirements> {
        let ext = ExternalMemoryBufferCreateInfo {
            handle_types: HOST_ALLOCATION,
            ..Default::default()
        };

        let info = BufferCreateInfo {
            p_next: from_ref(&ext).cast(),
            size: len as u64,
            usage,
            ..Default::default()
        };

        let mut req = MemoryRequirements::default();

        // SAFETY: host import is supported for this usage; query requirements before binding.
        unsafe {
            check(
                (self.functions.buffer)(self.dev.device(), &info, null(), &mut self.buffer),
                "vkCreateBuffer",
            )?;
            (self.functions.buffer_req)(self.dev.device(), self.buffer, &mut req);
        }

        Ok(req)
    }
}

/// Completed host allocation with no references to the imported image.
pub struct HostBuffer {
    pub(super) device: Rc<Device>,
    pub(super) buffer: Handle,
    pub(super) memory: Handle,
    pub(super) mapping: Option<Mapping>,
    pub(super) destroy: unsafe extern "system" fn(Handle, Handle, *const c_void),
    pub(super) free: unsafe extern "system" fn(Handle, Handle, *const c_void),
    pub(super) len: usize,
}

impl HostBuffer {
    /// Bytes of host memory this buffer imports (profiler memory gauge).
    pub fn bytes(&self) -> usize {
        self.len
    }
}

impl Drop for HostBuffer {
    fn drop(&mut self) {
        // SAFETY: only completed submissions enter the cache. The device is
        // live and each transferred handle has exactly one owner.
        unsafe {
            (self.destroy)(self.device.device(), self.buffer, null());
            crate::alloc_tag::release(self.memory);
            (self.free)(self.device.device(), self.memory, null());
        }
    }
}
