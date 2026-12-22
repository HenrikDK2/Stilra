use super::ffi::{PhysicalDeviceMemoryProperties2 as MemoryProperties, *};
use super::{Canvas, OutputTarget, layers::EffectImage, staging::Staging};
use std::ffi::CStr;
use std::ptr::from_mut;

pub(super) const BUDGET_EXTENSION: &CStr = c"VK_EXT_memory_budget";
pub(super) type BudgetQuery = unsafe extern "system" fn(Handle, *mut MemoryProperties);

/// Canvas storage, grouped by the owners that release it.
/// ```
/// # fn sample(canvas: &stilra_sys_vulkan::vk::Canvas) {
/// let bytes = canvas.memory().swapchain;
/// # }
/// ```
pub struct CanvasMemory {
    pub canvas: usize,
    pub swapchain: usize,
    pub backdrops: usize,
    pub output_stage: usize,
    pub uploads: usize,
    pub capture: usize,
    pub retired_textures: usize,
    /// Pooled, cached and retired effect image allocations; overlap `backdrops`.
    pub effect_allocations: [usize; 3],
    /// Upload-ring capacity, included in `uploads`.
    pub upload_ring: usize,
    /// Pending, in-flight, free and spare commit capacities, included in `uploads`.
    pub commit_capacities: [usize; 4],
}

/// Device allocation backing a live cached texture.
/// ```
/// # fn sample(canvas: &stilra_sys_vulkan::vk::Canvas) {
/// for texture in canvas.texture_memory() {
///     println!("{}: {}", texture.id, texture.bytes);
/// }
/// # }
/// ```
pub struct TextureMemory {
    pub id: u32,
    pub size: (u32, u32),
    pub bytes: usize,
}

/// Driver estimate for a Vulkan memory heap with budget support.
/// ```
/// # fn sample(canvas: &stilra_sys_vulkan::vk::Canvas) {
/// for heap in canvas.heap_memory() {
///     println!("{}: {} / {}", heap.index, heap.usage, heap.budget);
/// }
/// # }
/// ```
pub struct HeapMemory {
    pub index: u32,
    pub usage: u64,
    pub budget: u64,
}

impl Canvas {
    /// Create an independent offscreen attachment on the canvas device.
    pub fn offscreen_target(&self, width: u32, height: u32) -> std::io::Result<OutputTarget> {
        OutputTarget::new(self.target.graphics.clone(), width, height)
    }

    /// Sample retained renderer storage without allocating or waiting for the queue.
    pub fn memory(&self) -> CanvasMemory {
        let swapchain = self.chain.iter().flatten().chain(&self.pq_chain);
        let output_stage = self.hdr.as_ref().map_or(0, |hdr| hdr.image_bytes())
            + self.sdr.as_ref().map_or(0, EffectImage::bytes);
        let capture = self
            .capture
            .staging
            .iter()
            .chain(&self.capture.codes)
            .map(Staging::len)
            .sum();

        CanvasMemory {
            canvas: self.target.allocation_bytes,
            swapchain: swapchain
                .map(|target: &OutputTarget| target.allocation_bytes)
                .sum(),
            backdrops: self.effect_bytes(),
            output_stage,
            uploads: self.uploads.capacity_bytes() + self.commits.bytes(),
            capture,
            retired_textures: self
                .retired
                .iter()
                .map(|texture| texture.allocation_bytes())
                .sum(),
            effect_allocations: self.effects.allocations(),
            upload_ring: self.uploads.capacity_bytes(),
            commit_capacities: self.commits.memory(),
        }
    }

    /// Live blur-cache owner IDs, dimensions and device allocations. These overlap
    /// the cached effect aggregate; IDs are renderer cache IDs, not surface IDs.
    pub fn effect_cache_memory(&self) -> impl Iterator<Item = (u32, (u32, u32), usize)> + '_ {
        self.effects.cache_memory()
    }

    /// List cached textures and their device allocation sizes.
    pub fn texture_memory(&self) -> impl Iterator<Item = TextureMemory> + '_ {
        self.textures.iter().map(|(&id, texture)| {
            let (width, height, _) = texture.dimensions;
            TextureMemory {
                id,
                size: (width, height),
                bytes: texture.allocation_bytes(),
            }
        })
    }

    /// Query the driver's current usage and budget estimates for supported heaps.
    pub fn heap_memory(&self) -> impl Iterator<Item = HeapMemory> {
        let device = &self.target.graphics.device;
        let mut budget = PhysicalDeviceMemoryBudgetProperties::default();
        let mut properties = MemoryProperties {
            p_next: from_mut(&mut budget).cast(),
            ..Default::default()
        };

        if let Some(query) = device.memory_budget {
            // SAFETY: the live device advertised budget support. Both chained
            // output structures are writable and correctly initialized.
            unsafe { query(device.physical, &mut properties) };
        }

        (0..(properties.properties.memory_heap_count as usize).min(budget.usage.len())).map(
            move |index| HeapMemory {
                index: index as u32,
                usage: budget.usage[index],
                budget: budget.budget[index],
            },
        )
    }
}

impl OutputTarget {
    /// Device allocation backing this attachment, including driver padding.
    pub fn allocation_bytes(&self) -> usize {
        self.allocation_bytes
    }
}
