//! Import of dma-buf planes as a Vulkan image, and device memory allocation.
use super::*;
use planes::{PlaneFiles, VK_FORMAT_FEATURE_DISJOINT_BIT, VK_IMAGE_CREATE_DISJOINT_BIT};
use std::ffi::c_void;
use std::fs::File;

/// Memory type property flags when any memory type will do.
const ANY_MEMORY_PROPERTIES: u32 = 0;

fn modifier_matches(
    properties: &DrmFormatModifierPropertiesEXT,
    modifier: u64,
    planes: usize,
    disjoint: bool,
) -> bool {
    properties.drm_format_modifier == modifier
        && properties.drm_format_modifier_plane_count as usize == planes
        && (!disjoint
            || properties.drm_format_modifier_tiling_features & VK_FORMAT_FEATURE_DISJOINT_BIT != 0)
}

impl Work {
    /// Create `image` with modifier tiling and dma-buf external memory.
    /// `modifier` is the head of a DRM format modifier create-info chain;
    /// `flags` are `VkImageCreateFlags`.
    pub(super) fn create_image(
        &mut self,
        width: u32,
        height: u32,
        (format, flags): (u32, u32),
        usage: u32,
        modifier: *const c_void,
    ) -> Result<()> {
        let ext = ExternalMemoryImageCreateInfo {
            p_next: modifier,
            handle_types: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            ..Default::default()
        };

        let info = ImageCreateInfo {
            p_next: from_ref(&ext).cast(),
            flags,
            image_type: VK_IMAGE_TYPE_2D,
            format,
            extent: Extent3D {
                width,
                height,
                depth: 1,
            },
            mip_levels: 1,
            array_layers: 1,
            samples: VK_SAMPLE_COUNT_1_BIT,
            tiling: VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT,
            usage,
            ..Default::default()
        };

        // SAFETY: callers supply a live modifier chain and a supported format and usage.
        unsafe {
            check(
                (self.functions.image)(self.dev.device(), &info, null(), &mut self.image),
                "vkCreateImage",
            )
        }
    }

    /// Create `image` with `usage` over `planes` and bind its memory: one
    /// dma-buf, or one per Y'CbCr plane (a disjoint image). Fails for
    /// combinations the device cannot import.
    pub(super) fn import_image(
        &mut self,
        size: &ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        usage: u32,
    ) -> Result<Storage> {
        let ImageSize { width, height } = *size;
        let files = PlaneFiles::new(planes)?;
        let flags = files.create_flags();
        self.check_import_support(size, (format.raw(), flags), modifier, planes, usage)?;

        let layouts = files.layouts(size, format, planes)?;

        if modifier == DRM_FORMAT_MOD_LINEAR {
            files.check_linear_bounds(size, format, planes)?;
        }

        let explicit = ImageDrmFormatModifierExplicitCreateInfoEXT {
            drm_format_modifier: modifier,
            drm_format_modifier_plane_count: planes.len() as u32,
            p_plane_layouts: layouts.as_ptr(),
            ..Default::default()
        };

        let format = (format.raw(), flags);
        self.create_image(width, height, format, usage, from_ref(&explicit).cast())?;

        let storage = files.storage_fds()?;
        if files.disjoint {
            self.bind_disjoint_memory(files)?;
            return Ok(storage);
        }

        let len = files.metas.iter().next().expect("one plane at least").len();
        let file = files.files.into_iter().next().expect("one plane at least");

        self.bind_dmabuf_memory(file, len)?;
        Ok(storage)
    }

    /// Reject sizes, modifiers and plane counts the device cannot import with
    /// `usage` and image create `flags`.
    fn check_import_support(
        &self,
        size: &ImageSize,
        (format, flags): (u32, u32),
        modifier: u64,
        planes: &[Plane<'_>],
        usage: u32,
    ) -> Result<()> {
        // SAFETY: callers pass a `VkFormat` with constant usage and flags.
        let (features, max) =
            unsafe { self.dev.image_support_with(format, modifier, usage, flags) }?;
        let disjoint = flags & VK_IMAGE_CREATE_DISJOINT_BIT != 0;
        let advertised = |properties: &DrmFormatModifierPropertiesEXT| {
            modifier_matches(properties, modifier, planes.len(), disjoint)
        };

        // Evaluated in order: the modifier list query runs only for plausible requests.
        if size.width > max.width
            || size.height > max.height
            || planes.is_empty()
            || planes.len() > MAX_MODIFIER_PLANES
            // SAFETY: as above.
            || !unsafe {
                self.dev
                    .with_modifier_properties(format, |list| list.iter().any(advertised))
            }
            || features & VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT == 0
        {
            return Err(Error::other("unsupported copy modifier or plane count"));
        }

        Ok(())
    }

    /// Allocate dedicated memory importing `file` and bind it to `image`.
    /// Ownership of `file` moves to Vulkan once the import succeeds.
    fn bind_dmabuf_memory(&mut self, file: File, file_len: u64) -> Result<()> {
        let mut props = MemoryFdPropertiesKHR::default();
        let mut req = MemoryRequirements::default();

        // SAFETY: query this image and a live dma-buf fd before selecting compatible memory.
        unsafe {
            check(
                (self.functions.fd_props)(
                    self.dev.device(),
                    VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
                    file.as_raw_fd(),
                    &mut props,
                ),
                "vkGetMemoryFdPropertiesKHR",
            )?;
            (self.functions.image_req)(self.dev.device(), self.image, &mut req);
        }

        if req.size > file_len {
            return Err(Error::other("image exceeds dma-buf size"));
        }

        let import = ImportMemoryFdInfoKHR {
            handle_type: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            fd: file.as_raw_fd(),
            ..Default::default()
        };

        req.memory_type_bits &= props.memory_type_bits;
        self.image_memory(req, from_ref(&import).cast())?;
        let _driver_owned = file.into_raw_fd();

        // SAFETY: dedicated compatible memory at offset zero, owned until image destruction.
        unsafe {
            check(
                (self.functions.bind_image)(self.dev.device(), self.image, self.image_mem, 0),
                "vkBindImageMemory",
            )
        }
    }

    /// Allocate `image_mem` as a dedicated allocation for `image`.
    /// `chain` extends the allocation, e.g. with an import or export request.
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

        self.image_mem = self.allocate(req, ANY_MEMORY_PROPERTIES, from_ref(&dedicated).cast())?;
        Ok(())
    }

    /// Allocate memory of the first type allowed by `req` that has all `flags`.
    pub(super) fn allocate(
        &self,
        req: MemoryRequirements,
        flags: u32,
        chain: *const c_void,
    ) -> Result<Handle> {
        let mut props = PhysicalDeviceMemoryProperties::default();

        // SAFETY: the physical device belongs to the live instance; output matches the Vulkan ABI.
        unsafe {
            (self.dev.instance().functions().memory)(self.dev.physical(), &mut props);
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
                (self.functions.alloc)(self.dev.device(), &info, null(), &mut memory),
                "vkAllocateMemory",
            )?;
        }

        crate::alloc_tag::record(
            memory,
            stilra_sys_vulkan_api::vk::Category::ClientImport,
            &req,
        );
        Ok(memory)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn modifier_table_requires_matching_memory_planes() {
        let tiled = 0x0200_0000_28a6_7f04;
        // Model driver entries, including a modifier with a separate metadata plane.
        let table = [
            DrmFormatModifierPropertiesEXT {
                drm_format_modifier: 0,
                drm_format_modifier_plane_count: 1,
                drm_format_modifier_tiling_features: VK_FORMAT_FEATURE_DISJOINT_BIT,
            },
            DrmFormatModifierPropertiesEXT {
                drm_format_modifier: tiled,
                drm_format_modifier_plane_count: 2,
                drm_format_modifier_tiling_features: 0,
            },
        ];
        let accepts = |modifier, planes, disjoint| {
            table
                .iter()
                .any(|entry| modifier_matches(entry, modifier, planes, disjoint))
        };

        assert!(accepts(tiled, 2, false));
        assert!(!accepts(tiled, 1, false));
        assert!(!accepts(tiled, 2, true));
        assert!(!accepts(tiled + 1, 2, false));
        assert!(accepts(0, 1, true));
    }

    #[test]
    fn layouts_reject_odd_subsampled_sizes_and_short_strides() {
        let file = stilra_sys::memory::anonymous_file().unwrap();
        file.set_len(8192).unwrap();
        let plane = |offset, stride| Plane {
            fd: file.as_fd(),
            offset,
            stride,
        };

        let planes = [plane(0, 64), plane(1024, 64)];
        let files = PlaneFiles::new(&planes).unwrap();
        let size = |width, height| ImageSize { width, height };
        assert_eq!(files.storage_fds().unwrap().0.len(), 1);
        let other = stilra_sys::memory::anonymous_file().unwrap();
        let split = [
            plane(0, 64),
            Plane {
                fd: other.as_fd(),
                offset: 0,
                stride: 64,
            },
            plane(1024, 64),
        ];
        assert_eq!(
            PlaneFiles::new(&split)
                .unwrap()
                .storage_fds()
                .unwrap()
                .0
                .len(),
            2
        );
        let packed = [plane(0, 128)];
        assert!(files.layouts(&size(64, 15), Format::YUYV, &packed).is_ok());
        assert!(files.layouts(&size(63, 16), Format::YUYV, &packed).is_err());

        assert!(files.layouts(&size(64, 16), Format::NV12, &planes).is_ok());
        assert!(files.layouts(&size(63, 16), Format::NV12, &planes).is_err());
        assert!(files.layouts(&size(64, 15), Format::NV12, &planes).is_err());
        assert!(
            files
                .layouts(&size(128, 16), Format::NV12, &planes)
                .is_err()
        );

        let past_end = [plane(0, 64), plane(8192 - 32, 64)];
        let files = PlaneFiles::new(&past_end).unwrap();
        assert!(
            files
                .layouts(&size(64, 16), Format::NV12, &past_end)
                .is_err()
        );
    }
}
