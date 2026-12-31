//! A device-local image with what sampling it needs and, for render targets, a framebuffer.
//!
//! The image stays in `GENERAL` layout after its first use, so one descriptor set samples it
//! after any pass or upload that wrote it.
use super::constants::{
    VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_ONE, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_TYPE_2D, VK_SAMPLE_COUNT_1_BIT,
};
use super::ffi::*;
use super::pipelines::{VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, VK_IMAGE_VIEW_TYPE_2D};
use super::texture::color_range;
use super::{Category, QuadPipelines, check};
use std::io::Result;
use std::ptr::{null, null_mut};
use std::rc::Rc;

/// What [`DeviceImage::new`] creates: one level and layer of `width` x `height` texels.
pub struct ImageSpec {
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub usage: u32,
    /// Sample alpha as one, so that XRGB content is opaque.
    pub opaque: bool,
    /// Sample between texels.
    pub linear: bool,
    /// Render pass that draws into the image, if any.
    pub pass: Option<Handle>,
    pub category: Category,
}

/// Every handle starts null and is filled in construction order, so `Drop` releases a
/// partially constructed value correctly.
pub struct DeviceImage {
    pub(crate) graphics: Rc<QuadPipelines>,
    pub(crate) image: Handle,
    memory: Handle,
    pub(crate) allocation_bytes: usize,
    pub(crate) view: Handle,
    /// Null without a render pass.
    pub(crate) framebuffer: Handle,
    /// Descriptor pool holding exactly `set`.
    pool: Handle,
    /// Combined image sampler set for the quad pipelines' set layout.
    pub(crate) set: Handle,
}

impl DeviceImage {
    #[inline]
    pub fn graphics(&self) -> &Rc<QuadPipelines> {
        &self.graphics
    }

    #[inline]
    pub fn image(&self) -> Handle {
        self.image
    }

    #[inline]
    pub fn view(&self) -> Handle {
        self.view
    }

    /// Null without a render pass.
    #[inline]
    pub fn framebuffer(&self) -> Handle {
        self.framebuffer
    }

    /// Combined image sampler set for the quad pipelines' set layout.
    #[inline]
    pub fn set(&self) -> Handle {
        self.set
    }

    #[inline]
    pub fn allocation_bytes(&self) -> usize {
        self.allocation_bytes
    }

    /// # Safety
    ///
    /// `spec` must hold a format, usage and size this device can create, and its
    /// `pass`, if any, must be a live render pass of this device with one attachment
    /// of that format.
    pub unsafe fn new(graphics: Rc<QuadPipelines>, spec: &ImageSpec) -> Result<Self> {
        let sampler = if spec.linear {
            graphics.linear_sampler()
        } else {
            graphics.sampler()
        };
        let mut image = Self {
            graphics,
            image: null_mut(),
            memory: null_mut(),
            allocation_bytes: 0,
            view: null_mut(),
            framebuffer: null_mut(),
            pool: null_mut(),
            set: null_mut(),
        };

        image.allocate(spec)?;

        if let Some(pass) = spec.pass {
            image.attach(spec, pass)?;
        }

        let Self {
            graphics,
            view,
            pool,
            set,
            ..
        } = &mut image;
        // SAFETY: the view was just created and the sampler lives as long as `graphics`;
        // `image` owns both past the pool.
        unsafe { bind_general_view(graphics, *view, sampler, pool, set) }?;

        Ok(image)
    }

    /// Creates the image, its memory and its view.
    fn allocate(&mut self, spec: &ImageSpec) -> Result<()> {
        let device = self.graphics.device().device();
        let functions = &self.graphics.functions();

        let info = ImageCreateInfo {
            image_type: VK_IMAGE_TYPE_2D,
            format: spec.format,
            extent: Extent3D {
                width: spec.width,
                height: spec.height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            usage: spec.usage,
            ..Default::default()
        };

        let mut requirements = MemoryRequirements::default();

        // SAFETY: `info` describes a nonempty 2D image with one level and one layer, in a
        // format every device supports for this usage, and lives through the call.
        unsafe {
            check(
                (functions.create_image)(device, &info, null(), &mut self.image),
                "vkCreateImage",
            )?;
            (functions.image_requirements)(device, self.image, &mut requirements);
        }

        // SAFETY: this device's requirements for the image, no chain.
        self.memory = unsafe {
            self.graphics
                .allocate_memory(requirements, 0, null(), spec.category)
        }?;
        self.allocation_bytes = requirements.size as usize;

        let alpha = if spec.opaque {
            VK_COMPONENT_SWIZZLE_ONE
        } else {
            VK_COMPONENT_SWIZZLE_IDENTITY
        };
        let view = ImageViewCreateInfo {
            image: self.image,
            view_type: VK_IMAGE_VIEW_TYPE_2D,
            format: spec.format,
            components: ComponentMapping {
                a: alpha,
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

    /// Creates the framebuffer for `pass`, whose one attachment has the image's format.
    fn attach(&mut self, spec: &ImageSpec, pass: Handle) -> Result<()> {
        let info = FramebufferCreateInfo {
            render_pass: pass,
            attachment_count: 1,
            p_attachments: &self.view,
            width: spec.width,
            height: spec.height,
            layers: 1,
            ..Default::default()
        };

        // SAFETY: format, samples, size and usage of the view match the
        // single-attachment pass.
        unsafe {
            check(
                (self.graphics.functions().create_framebuffer)(
                    self.graphics.device().device(),
                    &info,
                    null(),
                    &mut self.framebuffer,
                ),
                "vkCreateFramebuffer",
            )
        }
    }
}

impl Drop for DeviceImage {
    fn drop(&mut self) {
        let device = self.graphics.device().device();
        let functions = &self.graphics.functions();

        // SAFETY: the owning canvas keeps the image until its last command completes, or
        // construction failed before use. Destroy calls accept null handles, and dependents
        // (pool, framebuffer, view) go before the image and its memory.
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
///
/// # Safety
///
/// `view` and `sampler` must be live handles of `graphics`' device that outlive `pool`.
pub unsafe fn bind_general_view(
    graphics: &QuadPipelines,
    view: Handle,
    sampler: Handle,
    pool: &mut Handle,
    set: &mut Handle,
) -> Result<()> {
    let device = graphics.device().device();
    let functions = &graphics.functions();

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
            p_set_layouts: &graphics.set_layout(),
            ..Default::default()
        };

        check(
            (functions.allocate_set)(device, &set_info, set),
            "vkAllocateDescriptorSets",
        )?;
    }

    // SAFETY: the set was just allocated; no command uses it yet.
    unsafe { point_set(graphics, *set, view, sampler) };

    Ok(())
}

/// Points combined image sampler `set` at `view`, sampled in `GENERAL` layout.
///
/// # Safety
///
/// No pending command may use `set`.
pub unsafe fn point_set(graphics: &QuadPipelines, set: Handle, view: Handle, sampler: Handle) {
    let image = DescriptorImageInfo {
        sampler,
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
    unsafe { (graphics.functions().update_set)(graphics.device().device(), 1, &write, 0, null()) };
}
