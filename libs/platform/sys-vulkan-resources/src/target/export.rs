//! The exported view of a shared output target.

use super::*;

impl OutputTarget {
    /// The dma-buf, chosen modifier and memory plane layout of this image.
    pub fn scanout_image(&self) -> Result<ScanoutImage> {
        if !self.shared {
            return Err(Error::other("output target has private memory"));
        }

        let device = self.graphics.device.device();
        let functions = &self.graphics.functions;
        let mut properties = ImageDrmFormatModifierPropertiesEXT::default();

        // SAFETY: the image was created with DRM format modifier tiling; the output
        // struct has the Vulkan layout.
        unsafe {
            check(
                (self
                    .graphics
                    .device
                    .modifier_fns
                    .as_ref()
                    .ok_or_else(|| Error::other("missing DRM modifier support"))?
                    .image_modifier)(device, self.image, &mut properties),
                "vkGetImageDrmFormatModifierPropertiesEXT",
            )?;
        }

        let modifier = properties.drm_format_modifier;
        let plane_count = self
            .graphics
            .device
            .modifier_properties(self.format.raw())
            .iter()
            .find(|candidate| candidate.drm_format_modifier == modifier)
            .map_or(1, |candidate| candidate.drm_format_modifier_plane_count);

        let mut planes = Vec::new();

        for index in 0..plane_count.min(4) {
            let subresource = ImageSubresource {
                aspect_mask: VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT << index,
                ..Default::default()
            };

            let mut layout = SubresourceLayout::default();

            // SAFETY: the plane index is below the modifier's memory plane count.
            unsafe {
                (functions.subresource_layout)(device, self.image, &subresource, &mut layout)
            };

            let offset = layout.offset.try_into().map_err(Error::other)?;
            let pitch = layout.row_pitch.try_into().map_err(Error::other)?;
            planes.push((offset, pitch));
        }

        Ok(ScanoutImage {
            fd: self.export_dmabuf()?,
            width: self.extent.width,
            height: self.extent.height,
            modifier,
            planes,
        })
    }
}

impl OutputTarget {
    /// Device allocation backing this attachment, including driver padding.
    #[inline]
    pub fn allocation_bytes(&self) -> usize {
        self.allocation_bytes
    }
}
