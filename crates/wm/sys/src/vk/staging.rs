use super::ffi::*;
use super::{QuadPipelines, check};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

pub(super) struct Staging {
    graphics: Rc<QuadPipelines>,
    pub buffer: Handle,
    memory: Handle,
    address: *mut u8,
    size: usize,
}

impl Staging {
    pub fn new(graphics: Rc<QuadPipelines>, size: usize, usage: u32) -> Result<Self> {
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
        staging.allocate(usage)?;
        Ok(staging)
    }

    fn allocate(&mut self, usage: u32) -> Result<()> {
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        let info = BufferCreateInfo {
            size: self.size as u64,
            usage,
            ..Default::default()
        };
        let mut requirements = MemoryRequirements::default();
        // SAFETY: buffer size is nonzero and private callers specify valid transfer usage.
        unsafe {
            check(
                (f.create_buffer)(dev, &info, null(), &mut self.buffer),
                "vkCreateBuffer",
            )?;
            (f.buffer_requirements)(dev, self.buffer, &mut requirements);
        }
        self.memory = self.graphics.allocate_memory(requirements, 6, null())?; // HOST_VISIBLE | HOST_COHERENT
        let mut ptr = null_mut();
        // SAFETY: selected memory supports host mapping and meets buffer requirements.
        unsafe {
            check(
                (f.bind_buffer)(dev, self.buffer, self.memory, 0),
                "vkBindBufferMemory",
            )?;
            check(
                (f.map_memory)(dev, self.memory, 0, self.size as u64, 0, &mut ptr),
                "vkMapMemory",
            )?;
        }
        self.address = ptr.cast();
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.size
    }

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

    pub fn dump_bytes(&self) -> &[u8] {
        // SAFETY: only dump calls this after its full image transfer and host barrier complete.
        unsafe { std::slice::from_raw_parts(self.address, self.size) }
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        // SAFETY: owner drains submitted commands before drop; partial allocations use null handles.
        unsafe {
            if !self.address.is_null() {
                (f.unmap_memory)(dev, self.memory);
            }
            (f.destroy_buffer)(dev, self.buffer, null());
            (f.free_memory)(dev, self.memory, null());
        }
    }
}
