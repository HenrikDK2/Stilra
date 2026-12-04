use super::ffi::*;
use super::pipelines::{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_IMAGE_VIEW_TYPE_2D};
use super::{Format, QuadPipelines, check};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// `VkImageType` from vulkan_core.h.
pub(super) const VK_IMAGE_TYPE_2D: u32 = 1;

/// `VkSampleCountFlagBits` from vulkan_core.h.
pub(super) const VK_SAMPLE_COUNT_1_BIT: u32 = 1;

// `VkImageLayout` values from vulkan_core.h.
pub(super) const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
pub(super) const VK_IMAGE_LAYOUT_GENERAL: u32 = 1;
pub(super) const VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL: u32 = 2;
pub(super) const VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL: u32 = 6;

/// `VkImageAspectFlagBits` from vulkan_core.h.
pub(super) const VK_IMAGE_ASPECT_COLOR_BIT: u32 = 0x1;

// `VkAccessFlagBits` from vulkan_core.h.
pub(super) const VK_ACCESS_SHADER_READ_BIT: u32 = 0x20;
pub(super) const VK_ACCESS_TRANSFER_WRITE_BIT: u32 = 0x1000;
pub(super) const VK_ACCESS_HOST_READ_BIT: u32 = 0x2000;
pub(super) const VK_ACCESS_MEMORY_READ_BIT: u32 = 0x8000;
pub(super) const VK_ACCESS_MEMORY_WRITE_BIT: u32 = 0x10000;

// `VkPipelineStageFlagBits` from vulkan_core.h.
pub(super) const VK_PIPELINE_STAGE_TRANSFER_BIT: u32 = 0x1000;
pub(super) const VK_PIPELINE_STAGE_HOST_BIT: u32 = 0x4000;
pub(super) const VK_PIPELINE_STAGE_ALL_COMMANDS_BIT: u32 = 0x10000;

/// `VK_QUEUE_FAMILY_IGNORED` from vulkan_core.h: no queue ownership transfer.
pub(super) const VK_QUEUE_FAMILY_IGNORED: u32 = u32::MAX;

// `VkImageUsageFlagBits` used by sampled surface textures.
const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x2;
const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x4;

// `VkComponentSwizzle` values from vulkan_core.h.
const VK_COMPONENT_SWIZZLE_IDENTITY: u32 = 0;
const VK_COMPONENT_SWIZZLE_ONE: u32 = 2;

/// Largest surface texture edge accepted, in pixels.
const MAX_TEXTURE_EDGE: u32 = 8192;

/// Sampled BGRA8 copy of one client surface, bound to its own descriptor set.
///
/// The image stays in `GENERAL` layout after its initial barrier, so uploads
/// and shader reads only need access barriers.
pub(super) struct Texture {
    graphics: Rc<QuadPipelines>,
    pub image: Handle,
    view: Handle,
    memory: Handle,
    /// Descriptor pool holding exactly `set`.
    pool: Handle,
    /// Combined image sampler set for the quad pipelines' set layout.
    pub set: Handle,
    /// Width, height and whether the alpha channel is sampled.
    /// Without alpha the view swizzles alpha to one (XRGB).
    pub dimensions: (u32, u32, bool),
}

impl Texture {
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32, alpha: bool) -> Result<Self> {
        if width == 0 || height == 0 || width > MAX_TEXTURE_EDGE || height > MAX_TEXTURE_EDGE {
            return Err(Error::other("invalid surface texture dimensions"));
        }

        let mut texture = Self {
            graphics,
            image: null_mut(),
            view: null_mut(),
            memory: null_mut(),
            pool: null_mut(),
            set: null_mut(),
            dimensions: (width, height, alpha),
        };

        texture.allocate()?;
        texture.bind()?;

        Ok(texture)
    }

    /// Creates the image, its memory and its view.
    fn allocate(&mut self) -> Result<()> {
        let (width, height, alpha) = self.dimensions;
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        let info = ImageCreateInfo {
            image_type: VK_IMAGE_TYPE_2D,
            format: Format::AR24.raw(),
            extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            usage: VK_IMAGE_USAGE_TRANSFER_DST_BIT | VK_IMAGE_USAGE_SAMPLED_BIT,
            ..Default::default()
        };

        let mut requirements = MemoryRequirements::default();

        // SAFETY: `info` describes a nonempty BGRA8 2D image with one level and
        // one layer and lives through the call; `self.image` receives the handle.
        unsafe {
            check(
                (functions.create_image)(device, &info, null(), &mut self.image),
                "vkCreateImage",
            )?;
            (functions.image_requirements)(device, self.image, &mut requirements);
        }

        self.memory = self.graphics.allocate_memory(requirements, 0, null())?;

        // Without alpha, sample alpha as ONE so XRGB content is opaque.
        let alpha_swizzle = if alpha {
            VK_COMPONENT_SWIZZLE_IDENTITY
        } else {
            VK_COMPONENT_SWIZZLE_ONE
        };
        let view = ImageViewCreateInfo {
            image: self.image,
            view_type: VK_IMAGE_VIEW_TYPE_2D,
            format: info.format,
            components: ComponentMapping {
                a: alpha_swizzle,
                ..Default::default()
            },
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: memory was allocated from the image's own requirements and is
        // unbound; the view covers the image's single color level and layer.
        unsafe {
            check(
                (functions.bind_image)(device, self.image, self.memory, 0),
                "vkBindImageMemory",
            )?;
            check(
                (functions.create_view)(device, &view, null(), &mut self.view),
                "vkCreateImageView",
            )
        }
    }

    /// Creates a one-set descriptor pool and points its set at the view.
    fn bind(&mut self) -> Result<()> {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        let size = DescriptorPoolSize {
            descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
            descriptor_count: 1,
        };

        let pool = DescriptorPoolCreateInfo {
            max_sets: 1,
            pool_size_count: 1,
            p_pool_sizes: &size,
            ..Default::default()
        };

        // SAFETY: pool and set layout both describe one combined image sampler,
        // so allocation of one set fits. Texture owns pool and set. The view and
        // sampler outlive the set, and the image stays in GENERAL layout.
        unsafe {
            check(
                (functions.create_descriptors)(device, &pool, null(), &mut self.pool),
                "vkCreateDescriptorPool",
            )?;

            let set = DescriptorSetAllocateInfo {
                descriptor_pool: self.pool,
                descriptor_set_count: 1,
                p_set_layouts: &self.graphics.set_layout,
                ..Default::default()
            };

            check(
                (functions.allocate_set)(device, &set, &mut self.set),
                "vkAllocateDescriptorSets",
            )?;

            let image = DescriptorImageInfo {
                sampler: self.graphics.sampler,
                image_view: self.view,
                image_layout: VK_IMAGE_LAYOUT_GENERAL,
            };

            let write = WriteDescriptorSet {
                dst_set: self.set,
                descriptor_count: 1,
                descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
                p_image_info: &image,
                ..Default::default()
            };

            (functions.update_set)(device, 1, &write, 0, null());
        }

        Ok(())
    }

    /// Records a barrier around a transfer into this texture.
    ///
    /// `initial` moves the fresh image from `UNDEFINED` to `GENERAL`.
    /// `sampled == false` precedes an upload: it waits for earlier uploads and
    /// shader reads. `sampled == true` follows an upload: it makes the
    /// transfer writes visible to fragment shader reads.
    pub fn barrier(&self, command: Handle, initial: bool, sampled: bool) {
        let src_access_mask = if initial {
            0
        } else if sampled {
            VK_ACCESS_TRANSFER_WRITE_BIT
        } else {
            VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_READ_BIT
        };

        let dst_access_mask = if sampled {
            VK_ACCESS_SHADER_READ_BIT
        } else {
            VK_ACCESS_TRANSFER_WRITE_BIT
        };

        let old_layout = if initial {
            VK_IMAGE_LAYOUT_UNDEFINED
        } else {
            VK_IMAGE_LAYOUT_GENERAL
        };

        let barrier = ImageMemoryBarrier {
            src_access_mask,
            dst_access_mask,
            old_layout,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image: self.image,
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: callers record outside a render pass, and this texture is in
        // `old_layout` (UNDEFINED before its first barrier, GENERAL after).
        unsafe { record_image_barrier(&self.graphics, command, &barrier) };
    }
}

/// Subresource range of a single-level, single-layer color image.
pub(super) fn color_range() -> ImageSubresourceRange {
    ImageSubresourceRange {
        aspect_mask: VK_IMAGE_ASPECT_COLOR_BIT,
        level_count: 1,
        layer_count: 1,
        ..Default::default()
    }
}

/// Records one image barrier between all commands before and after it.
///
/// # Safety
///
/// `command` must be a command buffer of `graphics`' device in the recording
/// state, outside a render pass, and `barrier.image` must be in
/// `barrier.old_layout` when the barrier executes.
pub(super) unsafe fn record_image_barrier(
    graphics: &QuadPipelines,
    command: Handle,
    barrier: &ImageMemoryBarrier,
) {
    // SAFETY: upheld by the caller; no memory or buffer barriers are passed,
    // so their null arrays have zero length.
    unsafe {
        (graphics.functions.barrier)(
            command,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            0,
            0,
            null(),
            0,
            null(),
            1,
            barrier,
        )
    };
}

impl Drop for Texture {
    fn drop(&mut self) {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        // SAFETY: canvas retains the texture until its last command completes,
        // or construction failed before use. Destroy calls accept null handles,
        // and dependents (pool, view) go before the image and its memory.
        unsafe {
            (functions.destroy_descriptors)(device, self.pool, null());
            (functions.destroy_view)(device, self.view, null());
            (functions.destroy_image)(device, self.image, null());
            (functions.free_memory)(device, self.memory, null());
        }
    }
}
