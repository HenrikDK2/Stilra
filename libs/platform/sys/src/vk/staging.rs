use super::ffi::*;
use super::{QuadPipelines, check};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// `VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT | VK_MEMORY_PROPERTY_HOST_COHERENT_BIT`.
const HOST_VISIBLE_COHERENT: u32 = 0x2 | 0x4;
/// `VK_MEMORY_PROPERTY_HOST_CACHED_BIT`.
const HOST_CACHED: u32 = 0x8;

/// Persistently mapped host-coherent buffer for image uploads and readback.
pub(super) struct Staging {
    graphics: Rc<QuadPipelines>,
    pub buffer: Handle,
    memory: Handle,
    /// Start of the mapping of all `size` bytes; null until mapped.
    address: *mut u8,
    size: usize,
}

impl Staging {
    /// Creates a mapped buffer of `size` bytes with `VkBufferUsageFlags` `usage`.
    pub fn new(graphics: Rc<QuadPipelines>, size: usize, usage: u32) -> Result<Self> {
        Self::mapped(graphics, size, usage, HOST_VISIBLE_COHERENT)
    }

    /// Readbacks prefer cached reads while uploads retain write-combined memory.
    pub fn readback(graphics: Rc<QuadPipelines>, size: usize, usage: u32) -> Result<Self> {
        Self::mapped(graphics, size, usage, HOST_VISIBLE_COHERENT | HOST_CACHED)
    }

    fn mapped(
        graphics: Rc<QuadPipelines>,
        size: usize,
        usage: u32,
        preferred: u32,
    ) -> Result<Self> {
        if size == 0 || size > isize::MAX as usize {
            return Err(Error::other("invalid staging length"));
        }

        let mut staging = Self {
            graphics,
            buffer: null_mut(),
            memory: null_mut(),
            address: null_mut(),
            size,
        };

        staging.allocate(usage, preferred)?;

        Ok(staging)
    }

    /// Creates, binds and maps the buffer. Handles stay null after a failure so
    /// `Drop` releases only what exists.
    fn allocate(&mut self, usage: u32, preferred: u32) -> Result<()> {
        let dev = self.graphics.device.device;
        let functions = &self.graphics.functions;
        let info = BufferCreateInfo {
            size: self.size as u64,
            usage,
            ..Default::default()
        };

        let mut requirements = MemoryRequirements::default();

        // SAFETY: buffer size is nonzero and private callers specify valid transfer usage.
        unsafe {
            check(
                (functions.create_buffer)(dev, &info, null(), &mut self.buffer),
                "vkCreateBuffer",
            )?;
            (functions.buffer_requirements)(dev, self.buffer, &mut requirements);
        }

        self.memory = self.graphics.allocate_memory_preferred(
            requirements,
            HOST_VISIBLE_COHERENT,
            preferred,
            null(),
        )?;

        let mut ptr = null_mut();

        // SAFETY: selected memory supports host mapping and meets buffer requirements.
        unsafe {
            check(
                (functions.bind_buffer)(dev, self.buffer, self.memory, 0),
                "vkBindBufferMemory",
            )?;
            check(
                (functions.map_memory)(dev, self.memory, 0, self.size as u64, 0, &mut ptr),
                "vkMapMemory",
            )?;
        }

        self.address = ptr.cast();

        Ok(())
    }

    /// Buffer size in bytes.
    pub fn len(&self) -> usize {
        self.size
    }

    /// Writes one row at `offset`: `source`, or `source.len()` bytes of the `solid`
    /// pixel repeated.
    pub fn write_row(&mut self, offset: usize, source: &[u8], solid: Option<[u8; 4]>) {
        assert!(offset <= self.size && source.len() <= self.size - offset);
        // SAFETY: mapped span is in bounds. Ring grants exclusive access before submit.
        // MaybeUninit accepts previously unwritten staging bytes.
        let row: &mut [std::mem::MaybeUninit<u8>] = unsafe {
            std::slice::from_raw_parts_mut(self.address.add(offset).cast(), source.len())
        };

        if let Some(color) = solid {
            row.as_chunks_mut::<4>()
                .0
                .fill(color.map(std::mem::MaybeUninit::new));
        } else {
            row.write_copy_of_slice(source);
        }
    }

    /// Whole mapped buffer, read after a completed readback.
    pub fn dump_bytes(&self) -> &[u8] {
        // SAFETY: callers wait for the initial full download and each subsequent
        // partial transfer and host barrier before reading.
        unsafe { std::slice::from_raw_parts(self.address, self.size) }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let dev = self.graphics.device.device;
        let functions = &self.graphics.functions;

        // SAFETY: owner drains commands before drop. Missing allocations have null handles.
        unsafe {
            if !self.address.is_null() {
                (functions.unmap_memory)(dev, self.memory);
            }

            (functions.destroy_buffer)(dev, self.buffer, null());
            (functions.free_memory)(dev, self.memory, null());
        }
    }
}
