use super::constants::{
    VK_ACCESS_SHADER_READ_BIT, VK_ACCESS_TRANSFER_WRITE_BIT, VK_COMPONENT_SWIZZLE_IDENTITY,
    VK_COMPONENT_SWIZZLE_ONE, VK_IMAGE_ASPECT_COLOR_BIT, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_TYPE_2D, VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
    VK_IMAGE_USAGE_SAMPLED_BIT, VK_IMAGE_USAGE_TRANSFER_DST_BIT, VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
    VK_PIPELINE_STAGE_ALL_COMMANDS_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
    VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT, VK_QUEUE_FAMILY_IGNORED,
    VK_SAMPLE_COUNT_1_BIT,
};
use super::ffi::*;
use super::pipelines::{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_IMAGE_VIEW_TYPE_2D};
use super::{Format, QuadPipelines, check};
use std::cell::Cell;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

mod target;
mod window;

use window::Window;

// `VkImageLayout` values from vulkan_core.h.

// `VkAccessFlagBits` from vulkan_core.h.

// `VkPipelineStageFlagBits` from vulkan_core.h.

// `VkImageUsageFlagBits` used by sampled surface textures.

// `VkComponentSwizzle` values from vulkan_core.h.

/// Largest surface texture edge accepted, in pixels.
pub const MAX_TEXTURE_EDGE: u32 = 8192;

/// Sampled BGRA8 copy of one client surface, bound to its own descriptor set.
///
/// The image stays in `GENERAL` layout after its initial barrier, so uploads
/// and shader reads only need access barriers.
pub(super) struct Texture {
    graphics: Rc<QuadPipelines>,
    image: Handle,
    view: Handle,
    memory: Handle,
    /// Framebuffer of a render target (`Texture::target`); null otherwise.
    pub(super) framebuffer: Handle,
    /// Created as a color attachment as well as a sampled image.
    attachment: bool,
    pub(super) allocation_bytes: usize,
    /// Descriptor pool holding exactly `set`.
    pool: Handle,
    /// Combined image sampler set for the quad pipelines' set layout.
    set: Handle,
    /// The canvas recording that last obtained an image or descriptor handle.
    last_recording: Cell<u64>,
    /// Width, height and whether the alpha channel is sampled.
    /// Without alpha the view swizzles alpha to one (XRGB).
    pub dimensions: (u32, u32, bool),
    /// Vulkan format of four-byte texels: BGRA8 or A2R10G10B10.
    pub format: u32,
    pub linear: bool,
    pub pixel_bytes: usize,
    /// Set on partial downscale sources; see `window`.
    window: Option<Window>,
    /// Buffer size a downscale target resamples (`vk::Downscale`).
    downscaled: Cell<Option<(u32, u32)>>,
}

impl Texture {
    pub fn new(
        graphics: Rc<QuadPipelines>,
        width: u32,
        height: u32,
        alpha: bool,
        format: Format,
        linear: bool,
    ) -> Result<Self> {
        let mut texture = Self::unallocated(graphics, (width, height, alpha), format, linear)?;

        texture.allocate()?;
        texture.bind()?;

        Ok(texture)
    }

    /// Fields of a texture with null handles, after checking its dimensions.
    fn unallocated(
        graphics: Rc<QuadPipelines>,
        (width, height, alpha): (u32, u32, bool),
        format: Format,
        linear: bool,
    ) -> Result<Self> {
        if width == 0 || height == 0 || width > MAX_TEXTURE_EDGE || height > MAX_TEXTURE_EDGE {
            return Err(Error::other("invalid surface texture dimensions"));
        }

        Ok(Self {
            graphics,
            image: null_mut(),
            view: null_mut(),
            memory: null_mut(),
            framebuffer: null_mut(),
            attachment: false,
            allocation_bytes: 0,
            pool: null_mut(),
            set: null_mut(),
            last_recording: Cell::new(0),
            dimensions: (width, height, alpha),
            format: format.raw(),
            linear,
            pixel_bytes: format.planes()[0].bytes as usize,
            window: None,
            downscaled: Cell::new(None),
        })
    }

    /// Creates the image, its memory and its view.
    fn allocate(&mut self) -> Result<()> {
        let (width, height, alpha) = self.dimensions;
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        let info = ImageCreateInfo {
            image_type: VK_IMAGE_TYPE_2D,
            format: self.format,
            extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            usage: VK_IMAGE_USAGE_TRANSFER_SRC_BIT
                | VK_IMAGE_USAGE_TRANSFER_DST_BIT
                | VK_IMAGE_USAGE_SAMPLED_BIT
                | if self.attachment {
                    VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
                } else {
                    0
                },
            ..Default::default()
        };

        let mut requirements = MemoryRequirements::default();

        // SAFETY: `info` describes a nonempty four-byte-texel 2D image with one level and
        // one layer and lives through the call; `self.image` receives the handle.
        unsafe {
            check(
                (functions.create_image)(device, &info, null(), &mut self.image),
                "vkCreateImage",
            )?;
            (functions.image_requirements)(device, self.image, &mut requirements);
        }

        self.memory = self.graphics.allocate_memory(
            requirements,
            0,
            null(),
            if self.attachment {
                super::Category::RenderTargets
            } else {
                super::Category::ShmUpload
            },
        )?;
        self.allocation_bytes = requirements.size as usize;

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
                sampler: if self.linear {
                    self.graphics.linear_sampler
                } else {
                    self.graphics.sampler
                },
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

    pub(super) fn recorded(&self, recording: u64) -> bool {
        self.last_recording.get() == recording
    }

    /// Image handle for a command recorded by the owning canvas.
    pub(super) fn image(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        self.image
    }

    /// Descriptor set for a command recorded by the owning canvas.
    pub(super) fn set(&self, recording: u64) -> Handle {
        self.last_recording.set(recording);
        self.set
    }

    /// Records the barrier moving the fresh image from `UNDEFINED` to
    /// `GENERAL` before its first upload. Later uploads need no per-texture
    /// barrier (see `Canvas::flush_uploads`).
    pub fn initialize(&self, command: Handle, recording: u64) {
        let barrier = ImageMemoryBarrier {
            src_access_mask: 0,
            dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT | VK_ACCESS_SHADER_READ_BIT,
            old_layout: VK_IMAGE_LAYOUT_UNDEFINED,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            dst_queue_family_index: VK_QUEUE_FAMILY_IGNORED,
            image: self.image(recording),
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: callers record outside a render pass, once, before any other
        // command uses this fresh texture.
        unsafe {
            record_image_barrier_stages(
                &self.graphics,
                command,
                VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                VK_PIPELINE_STAGE_TRANSFER_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
                &barrier,
            )
        };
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
    // SAFETY: upheld by the caller.
    unsafe {
        record_image_barrier_stages(
            graphics,
            command,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            VK_PIPELINE_STAGE_ALL_COMMANDS_BIT,
            barrier,
        )
    };
}

/// Records one image barrier between explicit `src_stage` and `dst_stage` masks.
///
/// # Safety
///
/// `command` must be a command buffer of `graphics`' device in the recording
/// state, outside a render pass, and `barrier.image` must be in
/// `barrier.old_layout` when the barrier executes.
pub(super) unsafe fn record_image_barrier_stages(
    graphics: &QuadPipelines,
    command: Handle,
    src_stage: u32,
    dst_stage: u32,
    barrier: &ImageMemoryBarrier,
) {
    // SAFETY: upheld by the caller; no memory or buffer barriers are passed,
    // so their null arrays have zero length.
    unsafe {
        (graphics.functions.barrier)(
            command,
            src_stage,
            dst_stage,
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
        // and dependents (pool, framebuffer, view) go before the image and its memory.
        unsafe {
            (functions.destroy_descriptors)(device, self.pool, null());
            (functions.destroy_framebuffer)(device, self.framebuffer, null());
            (functions.destroy_view)(device, self.view, null());
            (functions.destroy_image)(device, self.image, null());
            super::alloc_tag::release(self.memory);
            (functions.free_memory)(device, self.memory, null());
        }
    }
}
