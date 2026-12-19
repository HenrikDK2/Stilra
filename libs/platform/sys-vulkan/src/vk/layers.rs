//! Offscreen images for effects: backdrop layers and blur intermediates.
//!
//! Images stay in `GENERAL` layout, so one descriptor set samples them after
//! any render pass that wrote them. effect_pool.rs hands each request its
//! own image while its output is in use, then keeps images across frames.
use super::constants::{
    VK_ACCESS_COLOR_ATTACHMENT_READ_BIT, VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
    VK_ACCESS_SHADER_READ_BIT, VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_FORMAT_B8G8R8A8_UNORM,
    VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_UNDEFINED, VK_IMAGE_TYPE_2D,
    VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT, VK_IMAGE_USAGE_SAMPLED_BIT,
    VK_IMAGE_USAGE_TRANSFER_SRC_BIT, VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
    VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT, VK_QUEUE_FAMILY_IGNORED, VK_SAMPLE_COUNT_1_BIT,
};
use super::ffi::*;
use super::pipelines::{
    VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_FORMAT_R16G16B16A16_SFLOAT, VK_IMAGE_VIEW_TYPE_2D,
};

use super::texture::{color_range, record_image_barrier_stages};

use super::{QuadPipelines, check};
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

// `VkImageUsageFlagBits` used by effect images.

/// Barrier points around a render pass into an effect image.
#[derive(Clone, Copy)]
pub(super) enum Stage {
    /// Before a pass that overwrites what is read later: drop old contents.
    Discard,
    /// Before a pass into part of an image whose other texels stay valid.
    Preserve,
    /// After a pass: make the color writes visible to fragment shader reads.
    Written,
}

/// Pixel formats of effect images.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// BGRA8 backdrop layers, drawn with the quad pipelines.
    Layer,
    /// Persistent untuned BGRA8 scene, also readable by capture transfers.
    Sdr,
    /// RGBA16F blur intermediates.
    Float,
    /// Ten-bit PQ output codes, readable by transfers for frame dumps.
    Pq,
}

impl Kind {
    fn format(self) -> u32 {
        match self {
            Self::Layer | Self::Sdr => VK_FORMAT_B8G8R8A8_UNORM,
            Self::Float => VK_FORMAT_R16G16B16A16_SFLOAT,
            Self::Pq => VK_FORMAT_A2R10G10B10_UNORM_PACK32,
        }
    }

    fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Layer | Self::Sdr => 4,
            Self::Float => 8,
            Self::Pq => 4,
        }
    }

    fn usage(self) -> u32 {
        let drawn = VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;

        match self {
            Self::Float => drawn,
            // Layers patch capture readbacks (capture_patch.rs).
            Self::Layer | Self::Pq | Self::Sdr => drawn | VK_IMAGE_USAGE_TRANSFER_SRC_BIT,
        }
    }

    pub(super) fn pass(self, graphics: &QuadPipelines) -> Handle {
        match self {
            Self::Layer | Self::Sdr => graphics.layer_pass,
            Self::Float => graphics.float_pass,
            Self::Pq => graphics.hdr.pass,
        }
    }
}

/// One sampled color attachment with its framebuffer and descriptor set.
///
/// Every handle starts null and is filled in construction order, so `Drop`
/// releases a partially constructed value correctly.
pub(super) struct EffectImage {
    graphics: Rc<QuadPipelines>,
    pub(super) image: Handle,
    memory: Handle,
    pub(super) allocation_bytes: usize,
    pub(super) view: Handle,
    pub(super) framebuffer: Handle,
    pool: Handle,
    pub(super) set: Handle,
    pub(super) kind: Kind,
    pub(super) width: u32,
    pub(super) height: u32,
    /// Frame number of the last request served by this image.
    pub(super) used: u64,
    /// Its last reader was recorded, so another pass may overwrite this image.
    pub(super) reusable: bool,
}

impl EffectImage {
    pub(super) fn new(
        graphics: Rc<QuadPipelines>,
        kind: Kind,
        width: u32,
        height: u32,
    ) -> Result<Self> {
        let mut image = Self {
            graphics,
            image: null_mut(),
            memory: null_mut(),
            allocation_bytes: 0,
            view: null_mut(),
            framebuffer: null_mut(),
            pool: null_mut(),
            set: null_mut(),
            kind,
            width,
            height,
            used: 0,
            reusable: false,
        };

        image.allocate()?;
        image.attach()?;
        image.bind()?;

        Ok(image)
    }

    /// Creates the image, its device-local memory and its view.
    fn allocate(&mut self) -> Result<()> {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        let info = ImageCreateInfo {
            image_type: VK_IMAGE_TYPE_2D,
            format: self.kind.format(),
            extent: Extent3D {
                width: self.width,
                height: self.height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            usage: self.kind.usage(),
            ..Default::default()
        };

        let mut requirements = MemoryRequirements::default();

        // SAFETY: `info` describes a nonempty 2D image with one level and layer
        // in a format every device supports for this usage.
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
            super::Category::RenderTargets,
        )?;
        self.allocation_bytes = requirements.size as usize;

        let view = ImageViewCreateInfo {
            image: self.image,
            view_type: VK_IMAGE_VIEW_TYPE_2D,
            format: info.format,
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: memory comes from the image's own requirements and is unbound;
        // the view covers the single color level and layer.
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

    /// Creates the framebuffer for this kind's render pass.
    fn attach(&mut self) -> Result<()> {
        let info = FramebufferCreateInfo {
            render_pass: self.kind.pass(&self.graphics),
            attachment_count: 1,
            p_attachments: &self.view,
            width: self.width,
            height: self.height,
            layers: 1,
            ..Default::default()
        };

        // SAFETY: format, samples, size and usage of the view match the pass.
        unsafe {
            check(
                (self.graphics.functions.create_framebuffer)(
                    self.graphics.device.device,
                    &info,
                    null(),
                    &mut self.framebuffer,
                ),
                "vkCreateFramebuffer",
            )
        }
    }

    /// Creates a one-set descriptor pool and points its set at the view.
    fn bind(&mut self) -> Result<()> {
        bind_general_view(&self.graphics, self.view, &mut self.pool, &mut self.set)
    }

    /// Records the barrier for `stage` of a render pass into this image.
    pub(super) fn barrier(&self, command: Handle, stage: Stage) {
        let written = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;
        let color_out = VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
        let frag = VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;

        let (src_stage, dst_stage, src_access_mask, dst_access_mask, old_layout) = match stage {
            Stage::Discard => (frag, color_out, 0, written, VK_IMAGE_LAYOUT_UNDEFINED),
            Stage::Preserve => (
                color_out | frag,
                color_out,
                written | VK_ACCESS_SHADER_READ_BIT,
                written | VK_ACCESS_COLOR_ATTACHMENT_READ_BIT,
                VK_IMAGE_LAYOUT_GENERAL,
            ),
            Stage::Written => (
                color_out,
                frag,
                written,
                VK_ACCESS_SHADER_READ_BIT,
                VK_IMAGE_LAYOUT_GENERAL,
            ),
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

        // SAFETY: callers record outside a render pass. Discard is used only
        // where the pass overwrites everything later read; preserving and
        // written images are in GENERAL after their first pass.
        unsafe {
            record_image_barrier_stages(&self.graphics, command, src_stage, dst_stage, &barrier);
        }
    }

    pub(super) fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * self.kind.bytes_per_pixel()
    }
}

impl Drop for EffectImage {
    fn drop(&mut self) {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        // SAFETY: the owning canvas drains its command slot before images drop;
        // destroy calls accept the null handles of a partial construction.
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

/// Creates a one-set descriptor pool in `pool` and points its `set` at `view`,
/// sampled in `GENERAL` layout. Handles are written as they are created, so the
/// caller frees a partial result.
pub(super) fn bind_general_view(
    graphics: &QuadPipelines,
    view: Handle,
    pool: &mut Handle,
    set: &mut Handle,
) -> Result<()> {
    let device = graphics.device.device;
    let functions = &graphics.functions;

    let size = DescriptorPoolSize {
        descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        descriptor_count: 1,
    };

    let pool_info = DescriptorPoolCreateInfo {
        max_sets: 1,
        pool_size_count: 1,
        p_pool_sizes: &size,
        ..Default::default()
    };

    // SAFETY: pool and set layout both describe one combined image sampler,
    // so one set fits. The view and sampler outlive the set, and the image
    // is in GENERAL layout whenever a shader samples it.
    unsafe {
        check(
            (functions.create_descriptors)(device, &pool_info, null(), pool),
            "vkCreateDescriptorPool",
        )?;

        let set_info = DescriptorSetAllocateInfo {
            descriptor_pool: *pool,
            descriptor_set_count: 1,
            p_set_layouts: &graphics.set_layout,
            ..Default::default()
        };

        check(
            (functions.allocate_set)(device, &set_info, set),
            "vkAllocateDescriptorSets",
        )?;
    }

    // SAFETY: the set was just allocated; no command uses it yet.
    unsafe { point_set(graphics, *set, view) };

    Ok(())
}

/// Points combined image sampler `set` at `view`, sampled in `GENERAL` layout.
///
/// # Safety
///
/// No pending command may use `set`.
pub(super) unsafe fn point_set(graphics: &QuadPipelines, set: Handle, view: Handle) {
    let image = DescriptorImageInfo {
        sampler: graphics.sampler,
        image_view: view,
        image_layout: VK_IMAGE_LAYOUT_GENERAL,
    };

    let write = WriteDescriptorSet {
        dst_set: set,
        descriptor_count: 1,
        descriptor_type: VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER,
        p_image_info: &image,
        ..Default::default()
    };

    // SAFETY: `set` and `view` belong to the device; the caller keeps the set idle.
    unsafe { (graphics.functions.update_set)(graphics.device.device, 1, &write, 0, null()) };
}
