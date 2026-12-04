use super::*;
use std::ffi::c_void;
use std::fs::File;
use std::os::unix::fs::MetadataExt;

impl Work {
    pub(super) fn create_image(
        &mut self,
        width: u32,
        height: u32,
        format: u32,
        usage: u32,
        modifier: *const c_void,
    ) -> Result<()> {
        let ext = ExternalMemoryImageCreateInfo {
            p_next: modifier,
            handle_types: 512,
            ..Default::default()
        };
        let info = ImageCreateInfo {
            p_next: from_ref(&ext).cast(),
            image_type: 1,
            format,
            extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: 1,
            tiling: 1000158000,
            usage,
            ..Default::default()
        };
        // SAFETY: callers supply live modifier chain and supported format/usage.
        unsafe {
            check(
                (self.f.image)(self.dev.device, &info, null(), &mut self.image),
                "vkCreateImage",
            )
        }
    }

    pub(super) fn import<'p>(
        &mut self,
        width: u32,
        height: u32,
        format: Format,
        modifier: u64,
        planes: &[Plane<'p>],
    ) -> Result<(BorrowedFd<'p>, OwnedFd)> {
        let format = format.raw();
        let (features, max) = self.dev.image_support(format, modifier, 1)?;
        if width > max.width
            || height > max.height
            || planes.is_empty()
            || planes.len() > 4
            || !self.dev.modifier_properties(format).iter().any(|m| {
                m.drm_format_modifier == modifier
                    && m.drm_format_modifier_plane_count as usize == planes.len()
            })
            || features & 4 == 0
        {
            return Err(Error::other("unsupported copy modifier or plane count"));
        }
        let fd = planes[0].fd;
        let wait = export_sync_file(fd, Access::Read)?;
        let file = File::from(fd.try_clone_to_owned()?);
        let meta = file.metadata()?;
        let mut layouts = Vec::with_capacity(planes.len());
        for plane in planes {
            let other = File::from(plane.fd.try_clone_to_owned()?).metadata()?;
            if (other.dev(), other.ino()) != (meta.dev(), meta.ino())
                || plane.offset >= meta.len()
                || plane.stride == 0
            {
                return Err(Error::other("invalid packed RGB modifier plane"));
            }
            layouts.push(SubresourceLayout {
                offset: plane.offset,
                row_pitch: plane.stride.into(),
                ..Default::default()
            });
        }
        if modifier == 0 {
            let plane = &planes[0];
            let row = u64::from(width) * 4;
            if u64::from(plane.stride) < row
                || plane
                    .offset
                    .checked_add(u64::from(height - 1) * u64::from(plane.stride))
                    .and_then(|n| n.checked_add(row))
                    .is_none_or(|end| end > meta.len())
            {
                return Err(Error::other("linear plane exceeds allocation"));
            }
        }
        let explicit = ImageDrmFormatModifierExplicitCreateInfoEXT {
            drm_format_modifier: modifier,
            drm_format_modifier_plane_count: planes.len() as u32,
            p_plane_layouts: layouts.as_ptr(),
            ..Default::default()
        };
        self.create_image(width, height, format, 1, from_ref(&explicit).cast())?;
        let mut props = MemoryFdPropertiesKHR::default();
        let mut req = MemoryRequirements::default();
        // SAFETY: query this image and live DMA_BUF fd before selecting compatible memory.
        unsafe {
            check(
                (self.f.fd_props)(self.dev.device, 512, file.as_raw_fd(), &mut props),
                "vkGetMemoryFdPropertiesKHR",
            )?;
            (self.f.image_req)(self.dev.device, self.image, &mut req);
        }
        if req.size > meta.len() {
            return Err(Error::other("image exceeds dma-buf size"));
        }
        let import = ImportMemoryFdInfoKHR {
            handle_type: 512,
            fd: file.as_raw_fd(),
            ..Default::default()
        };
        req.memory_type_bits &= props.memory_type_bits;
        self.image_memory(req, from_ref(&import).cast())?;
        let _ = file.into_raw_fd();
        // SAFETY: dedicated compatible memory, offset zero, owned through image destruction.
        unsafe {
            check(
                (self.f.bind_image)(self.dev.device, self.image, self.image_mem, 0),
                "vkBindImageMemory",
            )?;
        }
        Ok((fd, wait))
    }

    pub(super) fn image_memory(
        &mut self,
        req: MemoryRequirements,
        chain: *const c_void,
    ) -> Result<()> {
        let dedicated = MemoryDedicatedAllocateInfo {
            image: self.image,
            p_next: chain,
            ..Default::default()
        };
        self.image_mem = self.allocate(req, 0, from_ref(&dedicated).cast())?;
        Ok(())
    }

    pub(super) fn allocate(
        &self,
        req: MemoryRequirements,
        flags: u32,
        chain: *const c_void,
    ) -> Result<Handle> {
        let mut props = PhysicalDeviceMemoryProperties::default();
        // SAFETY: physical device belongs to live instance; output matches Vulkan ABI.
        unsafe {
            (self.dev.instance.f.memory)(self.dev.physical, &mut props);
        }
        let index = (0..props.memory_type_count)
            .find(|i| {
                req.memory_type_bits & (1 << i) != 0
                    && props.memory_types[*i as usize].property_flags & flags == flags
            })
            .ok_or_else(|| Error::other("no compatible Vulkan memory type"))?;
        let info = MemoryAllocateInfo {
            p_next: chain,
            allocation_size: req.size,
            memory_type_index: index,
            ..Default::default()
        };
        let mut memory = null_mut();
        // SAFETY: compatible type, size from requirements, live extension chain.
        unsafe {
            check(
                (self.f.alloc)(self.dev.device, &info, null(), &mut memory),
                "vkAllocateMemory",
            )?;
        }
        Ok(memory)
    }
}
