use super::*;
use std::ffi::c_void;
use std::ptr::from_mut;

use crate::syscall::{MAP_ANONYMOUS, MAP_FAILED, MAP_PRIVATE, PROT_READ, PROT_WRITE, mmap, munmap};

unsafe extern "C" {
    fn getpagesize() -> i32;
}

pub(super) struct Mapping {
    base: Handle,
    len: usize,
    pub(super) pixels: *mut c_void,
}

impl Mapping {
    fn new(size: usize, alignment: usize, page: usize) -> Result<Self> {
        let len = size
            .checked_add(alignment - page)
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
        let pixels = base.map_addr(|addr| addr.next_multiple_of(alignment));
        Ok(Self { base, len, pixels })
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: parent frees imported memory first, then releases this exact mmap region.
        unsafe {
            munmap(self.base, self.len);
        }
    }
}

impl Work {
    pub(super) fn host_buffer(&mut self, len: usize, usage: u32) -> Result<()> {
        const HOST: u32 = 128;
        let d = &self.dev;
        let query = PhysicalDeviceExternalBufferInfo {
            usage,
            handle_type: HOST,
            ..Default::default()
        };
        let mut caps = ExternalBufferProperties::default();
        let mut host = PhysicalDeviceExternalMemoryHostPropertiesEXT::default();
        let mut props = PhysicalDeviceProperties2 {
            p_next: from_mut(&mut host).cast(),
            ..Default::default()
        };
        // SAFETY: copy extension enabled; both output chains have live writable storage.
        unsafe {
            (d.instance.f.external_buffer)(d.physical, &query, &mut caps);
            (d.instance.f.properties)(d.physical, &mut props);
        }
        if caps.external_memory_properties.external_memory_features & 4 == 0 {
            return Err(Error::other("host buffer import unsupported"));
        }
        let ext = ExternalMemoryBufferCreateInfo {
            handle_types: HOST,
            ..Default::default()
        };
        let info = BufferCreateInfo {
            p_next: from_ref(&ext).cast(),
            size: len as u64,
            usage,
            ..Default::default()
        };
        let mut req = MemoryRequirements::default();
        // SAFETY: supported external buffer, query its requirements before binding.
        unsafe {
            check(
                (self.f.buffer)(d.device, &info, null(), &mut self.buffer),
                "vkCreateBuffer",
            )?;
            (self.f.buffer_req)(d.device, self.buffer, &mut req);
        }
        // SAFETY: Linux getpagesize has no preconditions and returns a positive power of two.
        let page = unsafe { getpagesize() } as usize;
        let align = page.max(host.min_imported_host_pointer_alignment as usize);
        let size = (req.size as usize)
            .checked_next_multiple_of(align)
            .ok_or_else(|| Error::other("host allocation overflow"))?;
        let mapping = Mapping::new(size, align, page)?;
        let mut types = MemoryHostPointerPropertiesEXT::default();
        // SAFETY: freshly mapped pointer satisfies queried minimum alignment.
        unsafe {
            check(
                (self.f.host_props)(d.device, HOST, mapping.pixels, &mut types),
                "vkGetMemoryHostPointerPropertiesEXT",
            )?;
        }
        let dedicated = MemoryDedicatedAllocateInfo {
            buffer: self.buffer,
            ..Default::default()
        };
        let import = ImportMemoryHostPointerInfoEXT {
            p_next: from_ref(&dedicated).cast(),
            handle_type: HOST,
            p_host_pointer: mapping.pixels,
            ..Default::default()
        };
        req.memory_type_bits &= types.memory_type_bits;
        req.size = size as u64;
        self.host = Some(mapping);
        self.buffer_mem = self.allocate(req, 6, from_ref(&import).cast())?;
        // SAFETY: compatible coherent host-visible memory retained until buffer destruction.
        unsafe {
            check(
                (self.f.bind_buffer)(d.device, self.buffer, self.buffer_mem, 0),
                "vkBindBufferMemory",
            )
        }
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

impl Drop for HostBuffer {
    fn drop(&mut self) {
        // SAFETY: only completed submissions enter the cache. The device is
        // live and each transferred handle has exactly one owner.
        unsafe {
            (self.destroy)(self.device.device, self.buffer, null());
            (self.free)(self.device.device, self.memory, null());
        }
    }
}
