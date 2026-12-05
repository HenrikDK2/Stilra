//! Offscreen images for effects: backdrop layers and blur intermediates.
//!
//! Images stay in `GENERAL` layout, so one descriptor set samples them after
//! any render pass that wrote them. effect_pool.rs hands each request its
//! own image for the frame and keeps images across frames, so steady effects
//! allocate nothing.
use super::ffi::*;
use super::pipelines::{
    VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_FORMAT_R16G16B16A16_SFLOAT, VK_IMAGE_VIEW_TYPE_2D,
};

use super::texture::{
    VK_ACCESS_SHADER_READ_BIT, VK_IMAGE_LAYOUT_GENERAL, VK_IMAGE_LAYOUT_UNDEFINED,
    VK_IMAGE_TYPE_2D, VK_QUEUE_FAMILY_IGNORED, VK_SAMPLE_COUNT_1_BIT, color_range,
    record_image_barrier,
};

use super::{QuadPipelines, check};
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

// `VkImageUsageFlagBits` used by effect images.
const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x4;
const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x10;

/// `VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT` from vulkan_core.h.
const VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT: u32 = 0x100;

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
    /// RGBA16F blur intermediates.
    Float,
}

impl Kind {
    fn format(self) -> u32 {
        match self {
            Self::Layer => super::pipelines::VK_FORMAT_B8G8R8A8_UNORM,
            Self::Float => VK_FORMAT_R16G16B16A16_SFLOAT,
        }
    }

    fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Layer => 4,
            Self::Float => 8,
        }
    }

    pub(super) fn pass(self, graphics: &QuadPipelines) -> Handle {
        match self {
            Self::Layer => graphics.layer_pass,
            Self::Float => graphics.float_pass,
        }
    }
}

/// One sampled color attachment with its framebuffer and descriptor set.
///
/// Every handle starts null and is filled in construction order, so `Drop`
/// releases a partially constructed value correctly.
pub(super) struct EffectImage {
    graphics: Rc<QuadPipelines>,
    image: Handle,
    memory: Handle,
    view: Handle,
    pub(super) framebuffer: Handle,
    pool: Handle,
    pub(super) set: Handle,
    pub(super) kind: Kind,
    pub(super) width: u32,
    pub(super) height: u32,
    /// Frame number of the last request served by this image.
    pub(super) used: u64,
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
            view: null_mut(),
            framebuffer: null_mut(),
            pool: null_mut(),
            set: null_mut(),
            kind,
            width,
            height,
            used: 0,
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
            usage: VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT,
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

        self.memory = self.graphics.allocate_memory(requirements, 0, null())?;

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
        // so one set fits. The view and sampler outlive the set, and the image
        // is in GENERAL layout whenever a shader samples it.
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

    /// Records the barrier for `stage` of a render pass into this image.
    pub(super) fn barrier(&self, command: Handle, stage: Stage) {
        let written = VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT;

        let (src_access_mask, dst_access_mask, old_layout) = match stage {
            Stage::Discard => (0, written, VK_IMAGE_LAYOUT_UNDEFINED),
            Stage::Preserve => (
                written | VK_ACCESS_SHADER_READ_BIT,
                written,
                VK_IMAGE_LAYOUT_GENERAL,
            ),
            Stage::Written => (written, VK_ACCESS_SHADER_READ_BIT, VK_IMAGE_LAYOUT_GENERAL),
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
        unsafe { record_image_barrier(&self.graphics, command, &barrier) };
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
            (functions.free_memory)(device, self.memory, null());
        }
    }
}
