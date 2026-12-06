use super::ffi::*;
use super::pipelines::VK_IMAGE_VIEW_TYPE_2D;
use super::texture::{VK_IMAGE_TYPE_2D, VK_SAMPLE_COUNT_1_BIT, color_range};
use super::{Format, QuadPipelines, check};
use std::io::{Error, Result};
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

// `VkImageUsageFlagBits` used by output targets.
const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x1;
const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x4;
const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x10;

/// `VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT` from vulkan_core.h.
const VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT: u32 = 0x2;

/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT` from vulkan_core.h.
const VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT: u32 = 0x200;

/// `VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT` from vulkan_core.h.
const VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT: u32 = 1_000_158_000;

/// Usage of every output target image.
/// Sampled by the HDR output stage, which converts the SDR frame to output light.
const OUTPUT_USAGE: u32 = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
    | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
    | VK_IMAGE_USAGE_SAMPLED_BIT;

/// Persistent BGRA8 attachment. CPU access requires an explicit transfer.
///
/// Offscreen targets use optimal tiling in private memory. Scanout targets use
/// dedicated exportable memory and a DRM format modifier.
pub struct OutputTarget {
    pub(super) graphics: Rc<QuadPipelines>,
    pub(super) image: Handle,
    pub(super) memory: Handle,
    pub(super) allocation_bytes: usize,
    pub(super) view: Handle,
    /// Framebuffer of `view` for `graphics.pass`.
    pub(super) framebuffer: Handle,
    pub(super) extent: Extent2D,
    pub(super) format: Format,
    /// Also selects DRM modifier tiling at image creation.
    pub(super) shared: bool,
    /// What the last recorded command left the image in.
    pub(super) layout: Layout,
}

/// Image layout and ownership between frames.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    /// Never rendered: contents are undefined.
    Undefined,
    /// Color attachment, owned by the graphics queue.
    Attachment,
    /// Released to a foreign consumer (KMS) in the general layout.
    Foreign,
}

impl OutputTarget {
    pub fn new(graphics: Rc<QuadPipelines>, width: u32, height: u32) -> Result<Self> {
        Self::allocate(graphics, width, height, Format::AR24, false, None)
    }

    /// A target of `format` whose modifier the driver picks among `allowed` (every
    /// exportable one when `None`), for example the modifiers a KMS plane scans out.
    pub fn with_modifiers(
        graphics: Rc<QuadPipelines>,
        width: u32,
        height: u32,
        format: Format,
        allowed: Option<&[u64]>,
    ) -> Result<Self> {
        if graphics.device.modifier_fns.is_none() {
            return Err(Error::other("scanout requires DRM format modifiers"));
        }

        Self::allocate(graphics, width, height, format, true, allowed)
    }

    fn allocate(
        graphics: Rc<QuadPipelines>,
        width: u32,
        height: u32,
        format: Format,
        shared: bool,
        allowed: Option<&[u64]>,
    ) -> Result<Self> {
        if width == 0 || height == 0 {
            return Err(Error::other("empty output target"));
        }

        let mut target = Self {
            graphics,
            image: null_mut(),
            memory: null_mut(),
            allocation_bytes: 0,
            view: null_mut(),
            framebuffer: null_mut(),
            extent: Extent2D { width, height },
            format,
            shared,
            layout: Layout::Undefined,
        };

        target.create_image(allowed)?;
        target.attach()?;

        Ok(target)
    }

    /// Lists modifiers of `format` that are exportable as DMA-BUF, large enough for
    /// this target and in `allowed`.
    fn exportable_modifiers(&self, format: u32, allowed: Option<&[u64]>) -> Result<Vec<u64>> {
        let device = &self.graphics.device;
        let mut modifiers = Vec::new();

        for candidate in device.modifier_properties(format) {
            let modifier = candidate.drm_format_modifier;
            let (features, limit) = device.image_support(format, modifier, OUTPUT_USAGE)?;
            let exportable = features & VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT != 0;
            let fits = self.extent.width <= limit.width && self.extent.height <= limit.height;
            let wanted = allowed.is_none_or(|allowed| allowed.contains(&modifier));

            if exportable && fits && wanted {
                modifiers.push(modifier);
            }
        }

        if modifiers.is_empty() {
            return Err(Error::other("no exportable output modifier"));
        }

        Ok(modifiers)
    }

    /// Create a modifier-backed scanout image or a private optimally tiled attachment.
    fn create_image(&mut self, allowed: Option<&[u64]>) -> Result<()> {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;
        let format = self.format.raw();

        let modifiers = if self.shared {
            self.exportable_modifiers(format, allowed)?
        } else {
            Vec::new()
        };

        let list = ImageDrmFormatModifierListCreateInfoEXT {
            drm_format_modifier_count: modifiers.len() as u32,
            p_drm_format_modifiers: modifiers.as_ptr(),
            ..Default::default()
        };

        let external = ExternalMemoryImageCreateInfo {
            p_next: from_ref(&list).cast(),
            handle_types: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            ..Default::default()
        };

        let info = ImageCreateInfo {
            p_next: if self.shared {
                from_ref(&external).cast()
            } else {
                null()
            },
            image_type: VK_IMAGE_TYPE_2D,
            format,
            extent: Extent3D {
                width: self.extent.width,
                height: self.extent.height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            tiling: if self.shared {
                VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT
            } else {
                0
            }, // OPTIMAL
            usage: OUTPUT_USAGE,
            ..Default::default()
        };

        let mut requirements = MemoryRequirements::default();

        // SAFETY: the modifier list contains only supported choices, and the
        // whole `p_next` chain lives through image creation.
        unsafe {
            check(
                (functions.create_image)(device, &info, null(), &mut self.image),
                "vkCreateImage",
            )?;
            (functions.image_requirements)(device, self.image, &mut requirements);
        }

        self.allocate_target_memory(requirements)
    }

    /// Bind dedicated memory, enabling export only for modifier-backed images.
    fn allocate_target_memory(&mut self, requirements: MemoryRequirements) -> Result<()> {
        let export = ExportMemoryAllocateInfo {
            handle_types: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            ..Default::default()
        };

        let dedicated = MemoryDedicatedAllocateInfo {
            p_next: if self.shared {
                from_ref(&export).cast()
            } else {
                null()
            },
            image: self.image,
            ..Default::default()
        };

        let chain = from_ref(&dedicated).cast();
        self.memory = self.graphics.allocate_memory(requirements, 0, chain)?;
        self.allocation_bytes = requirements.size as usize;

        // SAFETY: the dedicated allocation was sized and typed from this image's
        // requirements, and the image has no memory bound yet.
        unsafe {
            check(
                (self.graphics.functions.bind_image)(
                    self.graphics.device.device,
                    self.image,
                    self.memory,
                    0,
                ),
                "vkBindImageMemory",
            )
        }
    }

    /// Creates the color view and the framebuffer used by the render pass.
    fn attach(&mut self) -> Result<()> {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        let view = ImageViewCreateInfo {
            image: self.image,
            view_type: VK_IMAGE_VIEW_TYPE_2D,
            format: self.format.raw(),
            subresource_range: color_range(),
            ..Default::default()
        };

        // SAFETY: the bound image has one color mip and array layer.
        unsafe {
            check(
                (functions.create_view)(device, &view, null(), &mut self.view),
                "vkCreateImageView",
            )?
        };

        let framebuffer = FramebufferCreateInfo {
            render_pass: if self.format == Format::XR30 {
                self.graphics.hdr.pass
            } else {
                self.graphics.pass
            },
            attachment_count: 1,
            p_attachments: &self.view,
            width: self.extent.width,
            height: self.extent.height,
            layers: 1,
            ..Default::default()
        };

        // SAFETY: attachment format, samples, size and usage match the render pass.
        unsafe {
            check(
                (functions.create_framebuffer)(device, &framebuffer, null(), &mut self.framebuffer),
                "vkCreateFramebuffer",
            )
        }
    }

    pub fn export_dmabuf(&self) -> Result<OwnedFd> {
        if !self.shared {
            return Err(Error::other("output target has private memory"));
        }

        let info = MemoryGetFdInfoKHR {
            memory: self.memory,
            handle_type: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            ..Default::default()
        };

        let mut fd = -1;

        // SAFETY: memory was allocated for DMA_BUF export. Success transfers
        // ownership of a fresh fd to the caller.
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
    /// Allocates memory of the first type allowed by `requirements` whose
    /// property flags include all of `flags`. `chain` is the `p_next` chain.
    pub(super) fn allocate_memory(
        &self,
        requirements: MemoryRequirements,
        flags: u32,
        chain: *const std::ffi::c_void,
    ) -> Result<Handle> {
        self.allocate_memory_preferred(requirements, flags, flags, chain)
    }

    /// Pick the first compatible type with the preferred flags, then try the required flags.
    pub(super) fn allocate_memory_preferred(
        &self,
        requirements: MemoryRequirements,
        required: u32,
        preferred: u32,
        chain: *const std::ffi::c_void,
    ) -> Result<Handle> {
        let device = &self.device;
        let mut properties = PhysicalDeviceMemoryProperties::default();

        // SAFETY: the physical device belongs to this instance, and `properties`
        // has the Vulkan layout.
        unsafe { (device.instance.functions.memory)(device.physical, &mut properties) };

        let compatible_type = |flags| {
            (0..properties.memory_type_count).find(|index| {
                let allowed = requirements.memory_type_bits & (1 << index) != 0;
                let type_flags = properties.memory_types[*index as usize].property_flags;
                allowed && type_flags & flags == flags
            })
        };

        let index = compatible_type(preferred)
            .or_else(|| compatible_type(required))
            .ok_or_else(|| Error::other("no compatible Vulkan graphics memory type"))?;

        let info = MemoryAllocateInfo {
            p_next: chain,
            allocation_size: requirements.size,
            memory_type_index: index,
            ..Default::default()
        };

        let mut memory = null_mut();

        // SAFETY: callers supply a live allocation chain. Size and type match the resource.
        unsafe {
            check(
                (self.functions.allocate_memory)(device.device, &info, null(), &mut memory),
                "vkAllocateMemory",
            )?
        };
        Ok(memory)
    }
}

impl Drop for OutputTarget {
    fn drop(&mut self) {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        // SAFETY: release dependents before storage. Missing resources have
        // null handles, which destroy calls accept.
        unsafe {
            (functions.destroy_framebuffer)(device, self.framebuffer, null());
            (functions.destroy_view)(device, self.view, null());
            (functions.destroy_image)(device, self.image, null());
            (functions.free_memory)(device, self.memory, null());
        }
    }
}
