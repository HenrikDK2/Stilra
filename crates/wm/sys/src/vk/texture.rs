use super::ffi::*;
use super::{Format, QuadPipelines, check};
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

pub(super) struct Texture {
    graphics: Rc<QuadPipelines>,
    pub image: Handle,
    view: Handle,
    memory: Handle,
    pool: Handle,
    pub set: Handle,
    pub dimensions: (u32, u32, bool),
}

impl Texture {
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32, alpha: bool) -> Result<Self> {
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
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

    fn allocate(&mut self) -> Result<()> {
        let (width, height, alpha) = self.dimensions;
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        let info = ImageCreateInfo {
            image_type: 1,
            format: Format::AR24.raw(),
            extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: 1,
            usage: 2 | 4, // TRANSFER_DST | SAMPLED
            ..Default::default()
        };
        let mut req = MemoryRequirements::default();
        // SAFETY: nonempty BGRA8 2D image, one sampled level.
        unsafe {
            check(
                (f.create_image)(dev, &info, null(), &mut self.image),
                "vkCreateImage",
            )?;
            (f.image_requirements)(dev, self.image, &mut req);
        }
        self.memory = self.graphics.allocate_memory(req, 0, null())?;
        let view = ImageViewCreateInfo {
            image: self.image,
            view_type: 1,
            format: info.format,
            components: ComponentMapping {
                a: if alpha { 0 } else { 2 },
                ..Default::default()
            }, // ONE for XRGB
            subresource_range: color_range(),
            ..Default::default()
        };
        // SAFETY: memory meets image requirements; view covers the single color level and layer.
        unsafe {
            check(
                (f.bind_image)(dev, self.image, self.memory, 0),
                "vkBindImageMemory",
            )?;
            check(
                (f.create_view)(dev, &view, null(), &mut self.view),
                "vkCreateImageView",
            )
        }
    }

    fn bind(&mut self) -> Result<()> {
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        let size = DescriptorPoolSize {
            descriptor_type: 1,
            descriptor_count: 1,
        };
        let pool = DescriptorPoolCreateInfo {
            max_sets: 1,
            pool_size_count: 1,
            p_pool_sizes: &size,
            ..Default::default()
        };
        // SAFETY: pool and layout both specify one combined image sampler; allocation lives with texture.
        unsafe {
            check(
                (f.create_descriptors)(dev, &pool, null(), &mut self.pool),
                "vkCreateDescriptorPool",
            )?;
            let set = DescriptorSetAllocateInfo {
                descriptor_pool: self.pool,
                descriptor_set_count: 1,
                p_set_layouts: &self.graphics.set_layout,
                ..Default::default()
            };
            check(
                (f.allocate_set)(dev, &set, &mut self.set),
                "vkAllocateDescriptorSets",
            )?;
            let image = DescriptorImageInfo {
                sampler: self.graphics.sampler,
                image_view: self.view,
                image_layout: 1,
            }; // GENERAL
            let write = WriteDescriptorSet {
                dst_set: self.set,
                descriptor_count: 1,
                descriptor_type: 1,
                p_image_info: &image,
                ..Default::default()
            };
            (f.update_set)(dev, 1, &write, 0, null());
        }
        Ok(())
    }

    pub fn barrier(&self, command: Handle, initial: bool, sampled: bool) {
        let barrier = ImageMemoryBarrier {
            src_access_mask: if initial {
                0
            } else if sampled {
                0x1000
            } else {
                0x1020
            },
            dst_access_mask: if sampled { 0x20 } else { 0x1000 },
            old_layout: if initial { 0 } else { 1 },
            new_layout: 1,
            src_queue_family_index: u32::MAX,
            dst_queue_family_index: u32::MAX,
            image: self.image,
            subresource_range: color_range(),
            ..Default::default()
        };
        // SAFETY: command records outside render pass. Texture stays GENERAL after initialization.
        unsafe {
            (self.graphics.functions.barrier)(
                command,
                0x10000,
                0x10000,
                0,
                0,
                null(),
                0,
                null(),
                1,
                &barrier,
            )
        };
    }
}

fn color_range() -> ImageSubresourceRange {
    ImageSubresourceRange {
        aspect_mask: 1,
        level_count: 1,
        layer_count: 1,
        ..Default::default()
    }
}

impl Drop for Texture {
    fn drop(&mut self) {
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        // SAFETY: canvas retains texture until command completion, or construction failed.
        unsafe {
            (f.destroy_descriptors)(dev, self.pool, null());
            (f.destroy_view)(dev, self.view, null());
            (f.destroy_image)(dev, self.image, null());
            (f.free_memory)(dev, self.memory, null());
        }
    }
}
