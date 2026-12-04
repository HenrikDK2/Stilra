use super::ffi::*;
use super::{Format, QuadPipelines, check};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// Persistent BGRA8 attachment. CPU access requires an explicit transfer.
pub struct OutputTarget {
    pub(super) graphics: Rc<QuadPipelines>,
    pub(super) image: Handle,
    memory: Handle,
    view: Handle,
    pub(super) framebuffer: Handle,
    pub(super) extent: Extent2D,
}

impl OutputTarget {
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::other("empty output target"));
        }
        let mut target = Self {
            graphics,
            image: null_mut(),
            memory: null_mut(),
            view: null_mut(),
            framebuffer: null_mut(),
            extent: Extent2D { width, height },
        };
        target.create_image()?;
        target.attach()?;
        Ok(target)
    }

    fn create_image(&mut self) -> Result<()> {
        let dev = &self.graphics.device;
        let f = &self.graphics.functions;
        let format = Format::AR24.raw();
        let usage = 16 | 1; // COLOR_ATTACHMENT | TRANSFER_SRC
        let mut modifiers = Vec::new();
        for candidate in dev.modifier_properties(format) {
            let modifier = candidate.drm_format_modifier;
            let (features, limit) = dev.image_support(format, modifier, usage)?;
            if features & 2 != 0
                && self.extent.width <= limit.width
                && self.extent.height <= limit.height
            {
                modifiers.push(modifier);
            }
        }
        if modifiers.is_empty() {
            return Err(Error::other("no exportable BGRA8 output modifier"));
        }
        let list = ImageDrmFormatModifierListCreateInfoEXT {
            drm_format_modifier_count: modifiers.len() as u32,
            p_drm_format_modifiers: modifiers.as_ptr(),
            ..Default::default()
        };
        let external = ExternalMemoryImageCreateInfo {
            p_next: from_ref(&list).cast(),
            handle_types: 512, // DMA_BUF
            ..Default::default()
        };
        let info = ImageCreateInfo {
            p_next: from_ref(&external).cast(),
            image_type: 1,
            format,
            extent: Extent3D {
                width: self.extent.width,
                height: self.extent.height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: 1,
            tiling: 1000158000, // DRM_FORMAT_MODIFIER_EXT
            usage,
            ..Default::default()
        };
        let mut requirements = MemoryRequirements::default();
        // SAFETY: modifier list contains only supported choices and lives through creation.
        unsafe {
            check(
                (f.create_image)(dev.device, &info, null(), &mut self.image),
                "vkCreateImage",
            )?;
            (f.image_requirements)(dev.device, self.image, &mut requirements);
        }
        let export = ExportMemoryAllocateInfo {
            handle_types: 512,
            ..Default::default()
        };
        let dedicated = MemoryDedicatedAllocateInfo {
            p_next: from_ref(&export).cast(),
            image: self.image,
            ..Default::default()
        };
        self.memory =
            self.graphics
                .allocate_memory(requirements, 0, from_ref(&dedicated).cast())?;
        // SAFETY: dedicated compatible allocation matches image requirements.
        unsafe {
            check(
                (f.bind_image)(dev.device, self.image, self.memory, 0),
                "vkBindImageMemory",
            )
        }
    }

    fn attach(&mut self) -> Result<()> {
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        let view = ImageViewCreateInfo {
            image: self.image,
            view_type: 1, // 2D
            format: Format::AR24.raw(),
            subresource_range: ImageSubresourceRange {
                aspect_mask: 1,
                level_count: 1,
                layer_count: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: bound image has one color mip and array layer.
        unsafe {
            check(
                (f.create_view)(dev, &view, null(), &mut self.view),
                "vkCreateImageView",
            )?
        };
        let framebuffer = FramebufferCreateInfo {
            render_pass: self.graphics.pass,
            attachment_count: 1,
            p_attachments: &self.view,
            width: self.extent.width,
            height: self.extent.height,
            layers: 1,
            ..Default::default()
        };
        // SAFETY: attachment format, samples, size and usage match render pass.
        unsafe {
            check(
                (f.create_framebuffer)(dev, &framebuffer, null(), &mut self.framebuffer),
                "vkCreateFramebuffer",
            )
        }
    }

    pub fn export_dmabuf(&self) -> Result<OwnedFd> {
        let info = MemoryGetFdInfoKHR {
            memory: self.memory,
            handle_type: 512,
            ..Default::default()
        };
        let mut fd = -1;
        // SAFETY: memory was allocated for DMA_BUF export. Success transfers a fresh fd.
        unsafe {
            check(
                (self.graphics.functions.memory_fd)(self.graphics.device.device, &info, &mut fd),
                "vkGetMemoryFdKHR",
            )?;
            Ok(OwnedFd::from_raw_fd(fd))
        }
    }
}

impl QuadPipelines {
    pub(super) fn allocate_memory(
        &self,
        requirements: MemoryRequirements,
        flags: u32,
        chain: *const std::ffi::c_void,
    ) -> Result<Handle> {
        let dev = &self.device;
        let mut props = PhysicalDeviceMemoryProperties::default();
        // SAFETY: physical device belongs to this instance and output has the Vulkan layout.
        unsafe { (dev.instance.f.memory)(dev.physical, &mut props) };
        let index = (0..props.memory_type_count)
            .find(|i| {
                requirements.memory_type_bits & (1 << i) != 0
                    && props.memory_types[*i as usize].property_flags & flags == flags
            })
            .ok_or_else(|| Error::other("no compatible Vulkan graphics memory type"))?;
        let info = MemoryAllocateInfo {
            p_next: chain,
            allocation_size: requirements.size,
            memory_type_index: index,
            ..Default::default()
        };
        let mut memory = null_mut();
        // SAFETY: private callers supply a live chain for the resource; type and size match requirements.
        unsafe {
            check(
                (self.functions.allocate_memory)(dev.device, &info, null(), &mut memory),
                "vkAllocateMemory",
            )?
        };
        Ok(memory)
    }
}

impl Drop for OutputTarget {
    fn drop(&mut self) {
        let dev = self.graphics.device.device;
        let f = &self.graphics.functions;
        // SAFETY: release dependents before attachment storage. Null handles cover partial creation.
        unsafe {
            (f.destroy_framebuffer)(dev, self.framebuffer, null());
            (f.destroy_view)(dev, self.view, null());
            (f.destroy_image)(dev, self.image, null());
            (f.free_memory)(dev, self.memory, null());
        }
    }
}
