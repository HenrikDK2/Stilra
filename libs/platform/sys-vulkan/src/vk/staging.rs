use super::commit_pool::SPARE_NS;
use super::ffi::*;
use super::{QuadPipelines, check};
use std::cell::Cell;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// Smallest reusable staging chunk. Round growth up to reuse space across damage sizes.
const MIN_CHUNK_SIZE: usize = 64 * 1024;
/// Above this, chunks grow in multiples of 1 MiB instead of doubling (matches `commit_pool`).
const LARGE_CHUNK_STEP: usize = 1 << 20;
const RETAINED_BYTES: usize = 512 * 1024;

fn chunk_capacity(size: usize) -> usize {
    if size > LARGE_CHUNK_STEP {
        size.next_multiple_of(LARGE_CHUNK_STEP)
    } else {
        size.next_power_of_two().max(MIN_CHUNK_SIZE)
    }
}

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;

/// One persistent staging buffer and the bytes reserved in it this frame.
struct Chunk {
    staging: Staging,
    used: usize,
    /// When we completed the last frame that wrote this chunk.
    last_used_ns: u64,
}

/// Write cursor wraps only after the previous submission completes.
pub(super) struct UploadRing {
    /// Always starts with the retained chunk.
    chunks: Vec<Chunk>,
    /// First chunk that may still have room; earlier chunks are full this frame.
    index: usize,
    /// Reclaim after presentation if this frame does not reuse the chunk.
    expired: Option<usize>,
    /// Copies were recorded since the last `Canvas::flush_uploads`.
    pub(super) unflushed: Cell<bool>,
    /// A pass that may sample textures was recorded this frame.
    pub(super) sampled: Cell<bool>,
}

impl UploadRing {
    /// Keep a small chunk ready for the first damaged frame after idle.
    pub(super) fn new(graphics: &Rc<QuadPipelines>) -> Result<Self> {
        let staging = Staging::new(graphics.clone(), RETAINED_BYTES, BUFFER_USAGE_TRANSFER_SRC)?;

        // Fault in the mapping before the first small upload.
        // SAFETY: the entire mapping is exclusively owned and unused by the GPU.
        unsafe {
            staging.address.write_bytes(0, staging.size);
        }

        Ok(Self {
            chunks: vec![Chunk {
                staging,
                used: 0,
                last_used_ns: 0,
            }],
            index: 0,
            expired: None,
            unflushed: Cell::new(false),
            sampled: Cell::new(false),
        })
    }

    pub(super) fn capacity_bytes(&self) -> usize {
        self.chunks.iter().map(|chunk| chunk.staging.len()).sum()
    }

    pub(super) fn has_transient_chunks(&self) -> bool {
        self.chunks.len() > 1
    }

    /// Call after the upload copies complete.
    pub(super) fn trim_completed(&mut self) {
        self.expired = None;
        self.index = 0;
        self.chunks.truncate(1);
    }

    /// Empties every chunk for the next frame. Call only after the previous
    /// submission completed.
    pub fn rewind(&mut self) {
        let now = if self.has_transient_chunks() {
            stilra_sys::time::monotonic_ns()
        } else {
            0
        };

        self.rewind_at(now);
    }

    fn rewind_at(&mut self, now: u64) {
        // Continuous submissions postpone the idle trim. Give unused chunks the
        // same reuse window as commit spares, keeping the first mapping warm.
        self.chunks[0].used = 0;
        self.expired = None;

        for (index, chunk) in self.chunks.iter_mut().enumerate().skip(1) {
            if chunk.used != 0 {
                chunk.used = 0;
                chunk.last_used_ns = now;
            } else if now.saturating_sub(chunk.last_used_ns) >= SPARE_NS {
                self.expired = Some(index);
            }
        }

        self.index = 0;
        self.unflushed.set(false);
        self.sampled.set(false);
    }

    /// Keep driver unmaps out of composition. The prior frame finished before
    /// rewind and a nonzero cursor means the new frame still needs this chunk.
    pub(super) fn release_unused(&mut self) {
        if let Some(index) = self.expired.take()
            && self.chunks[index].used == 0
        {
            self.chunks.remove(index);

            if index < self.index {
                self.index -= 1;
            }
        }
    }

    /// Reserves `size` bytes in the first chunk with room at or after the cursor,
    /// appending a new chunk when none fits. Returns the chunk and the reserved offset.
    pub(super) fn reserve(
        &mut self,
        graphics: &Rc<QuadPipelines>,
        size: usize,
        alignment: usize,
    ) -> Result<(&mut Staging, usize, bool)> {
        while let Some(chunk) = self.chunks.get_mut(self.index) {
            let offset = chunk.used.next_multiple_of(alignment);

            if chunk.staging.len().saturating_sub(offset) >= size {
                break;
            }

            self.index += 1;
        }

        let grew = self.index == self.chunks.len();

        if grew {
            let capacity = chunk_capacity(size);
            let staging = Staging::new(graphics.clone(), capacity, BUFFER_USAGE_TRANSFER_SRC)?;
            self.chunks.push(Chunk {
                staging,
                used: 0,
                last_used_ns: 0,
            });
        }

        let chunk = &mut self.chunks[self.index];
        let offset = chunk.used.next_multiple_of(alignment);
        chunk.used = offset + size;
        Ok((&mut chunk.staging, offset, grew))
    }
}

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
            super::Category::Staging,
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

    /// Writes pixels at `offset`: `source`, or `source.len()` bytes of the `solid`
    /// pixel repeated.
    pub fn write_pixels(&mut self, offset: usize, source: &[u8], solid: Option<[u8; 4]>) {
        assert!(offset <= self.size && source.len() <= self.size - offset);
        // SAFETY: mapped span is in bounds. Ring grants exclusive access before submit.
        // MaybeUninit accepts previously unwritten staging bytes.
        let pixels: &mut [std::mem::MaybeUninit<u8>] = unsafe {
            std::slice::from_raw_parts_mut(self.address.add(offset).cast(), source.len())
        };

        if let Some(color) = solid {
            pixels
                .as_chunks_mut::<4>()
                .0
                .fill(color.map(std::mem::MaybeUninit::new));
        } else {
            pixels.write_copy_of_slice(source);
        }
    }

    /// Zeroes the mapping, so it can be viewed as initialized bytes.
    pub fn zero(&self) {
        // SAFETY: the whole mapping is exclusively owned and unused by the GPU.
        unsafe { self.address.write_bytes(0, self.size) };
    }

    /// The first `len` mapped bytes, zeroed at creation, for a commit-time copy.
    pub fn bytes_mut(&mut self, len: usize) -> &mut [u8] {
        assert!(len <= self.size);

        // SAFETY: mapped, initialized by `zero`, and exclusively borrowed through `self`.
        unsafe { std::slice::from_raw_parts_mut(self.address, len) }
    }

    /// Start of the mapping, for a writer that zeroes it before viewing it as bytes.
    pub fn address(&mut self) -> *mut u8 {
        self.address
    }

    /// Whether this buffer belongs to `graphics`' device.
    pub fn same_device(&self, graphics: &Rc<QuadPipelines>) -> bool {
        Rc::ptr_eq(&self.graphics, graphics)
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
            super::alloc_tag::release(self.memory);
            (functions.free_memory)(dev, self.memory, null());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flowing_frames_release_only_unused_upload_chunks() {
        let Ok(device) = crate::vk::Device::open(0) else {
            eprintln!("skipped: no Vulkan device");
            return;
        };
        let graphics = Rc::new(QuadPipelines::new(Rc::new(device)).unwrap());
        let mut ring = UploadRing::new(&graphics).unwrap();
        let small = LARGE_CHUNK_STEP;
        let large = 2 * small;
        let reserve = |ring: &mut UploadRing, size| ring.reserve(&graphics, size, 4).unwrap().2;

        assert!(reserve(&mut ring, small));
        assert!(reserve(&mut ring, large));
        ring.rewind_at(0);

        // Skip the middle chunk, reusing the larger one just before expiry.
        assert!(!reserve(&mut ring, large));
        ring.rewind_at(SPARE_NS - 1);
        assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + small + large);
        ring.rewind_at(SPARE_NS);
        assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + small + large);
        assert!(!reserve(&mut ring, large - 4));
        ring.release_unused();
        assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + large);

        // Removing the skipped chunk preserves the cursor in the active one.
        let (_, offset, grew) = ring.reserve(&graphics, 4, 4).unwrap();
        assert!(!grew);
        assert_eq!(offset, large - 4);
        ring.rewind_at(SPARE_NS + 1);
        assert!(!reserve(&mut ring, 4));
        ring.rewind_at(2 * SPARE_NS + 1);
        ring.release_unused();
        assert_eq!(ring.capacity_bytes(), RETAINED_BYTES);
        assert!(!ring.has_transient_chunks());

        // Simultaneous expiry must not stack multiple frees in a single frame.
        assert!(reserve(&mut ring, small));
        assert!(reserve(&mut ring, large));
        ring.rewind_at(3 * SPARE_NS);
        ring.rewind_at(4 * SPARE_NS);
        ring.release_unused();
        assert_eq!(ring.chunks.len(), 2);

        // A new write before presentation cancels expiry, even for a late flip.
        ring.rewind_at(4 * SPARE_NS + 1);
        assert!(!reserve(&mut ring, small));
        ring.release_unused();
        assert_eq!(ring.capacity_bytes(), RETAINED_BYTES + small);
    }

    #[test]
    fn large_chunks_round_to_one_mib_instead_of_doubling() {
        assert_eq!(chunk_capacity(1), MIN_CHUNK_SIZE);
        assert_eq!(chunk_capacity(300 * 1024), 512 * 1024);
        assert_eq!(chunk_capacity(LARGE_CHUNK_STEP), LARGE_CHUNK_STEP);
        assert_eq!(chunk_capacity(42 * (1 << 20) + 4096), 43 * (1 << 20));
    }
}
