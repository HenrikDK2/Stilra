//! Export packed RGB images for compositor interaction flows.
use super::*;
use std::os::fd::FromRawFd;

use super::super::Modifier;

/// Initial image content.
pub enum Content<'a> {
    /// Clear the whole image to one RGBA color.
    Solid([f32; 4]),
    /// Tightly packed four-byte texel rows, `width * height * 4` bytes.
    Pixels(&'a [u8]),
}

/// Layout of the image while the device writes it.
const WRITE_LAYOUT: u32 = VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL;

/// Create an AR24 image with `modifier`, fill it with `content`, and export it as
/// a dma-buf whose implicit write fence covers the fill. Returns the dma-buf and
/// each memory plane's `(offset, stride)`.
pub fn export_image(
    dev: &Rc<Device>,
    modifier: Modifier,
    width: u32,
    height: u32,
    content: Content,
) -> Result<(OwnedFd, Vec<(u64, u32)>)> {
    export_image_as(dev, (Format::AR24, modifier), width, height, content)
}

/// Export a packed 8-bit or ten-bit RGB image. `Pixels` uses the selected
/// format's byte order and word layout.
pub fn export_image_as(
    dev: &Rc<Device>,
    (format, modifier): (Format, Modifier),
    width: u32,
    height: u32,
    content: Content,
) -> Result<(OwnedFd, Vec<(u64, u32)>)> {
    if !matches!(
        format,
        Format::AR24
            | Format::XR24
            | Format::AB24
            | Format::XB24
            | Format::AR30
            | Format::XR30
            | Format::AB30
            | Format::XB30
    ) {
        return Err(Error::other("expected packed RGB export format"));
    }

    check_export_support(dev, (format, modifier), width, height)?;

    let mut work = Work::new(dev)?;
    let proc = dev.instance().functions().device_proc;
    // SAFETY: the instance's own lookup and the live device.
    let functions = unsafe { ProducerFns::load(proc, dev.device()) }?;
    work.create_exportable_image((format, modifier), width, height)?;

    if let Content::Pixels(pixels) = &content {
        work.stage_pixels(width, height, pixels)?;
    }

    work.begin()?;
    work.bind_export_image()?;
    work.record_fill(&functions, width, height, content, false);
    let written = work.submit(None)?;
    let (fd, planes) = export_planes(&work, &functions, modifier)?;
    import_sync_file(fd.as_fd(), Access::Write, written.as_fd())?;
    Ok((fd, planes))
}

mod reusable;
pub use reusable::ClearImage;

/// Reject empty or oversized images and modifiers the device cannot export.
fn check_export_support(
    dev: &Device,
    (format, modifier): (Format, Modifier),
    width: u32,
    height: u32,
) -> Result<()> {
    // SAFETY: a `VkFormat` and a constant usage.
    let (capabilities, extent) = unsafe {
        dev.image_support(
            format.raw(),
            modifier.value,
            VK_IMAGE_USAGE_TRANSFER_DST_BIT,
        )
    }?;
    let advertised = |properties: &DrmFormatModifierPropertiesEXT| {
        properties.drm_format_modifier == modifier.value
            && properties.drm_format_modifier_plane_count == modifier.planes
            && (1..=MAX_MODIFIER_PLANES as u32).contains(&modifier.planes)
    };

    // Evaluated in order: the modifier list query runs only for plausible requests.
    if capabilities & VK_EXTERNAL_MEMORY_FEATURE_EXPORTABLE_BIT == 0
        || width == 0
        || height == 0
        || width > extent.width
        || height > extent.height
        // SAFETY: as above.
        || !unsafe { dev.modifier_properties(format.raw()) }.iter().any(advertised)
    {
        return Err(Error::other("unsupported export image"));
    }

    Ok(())
}

impl Work {
    /// Create `image` with `modifier` and dedicated memory that exports as a dma-buf.
    fn create_exportable_image(
        &mut self,
        (format, modifier): (Format, Modifier),
        width: u32,
        height: u32,
    ) -> Result<()> {
        let modifiers = ImageDrmFormatModifierListCreateInfoEXT {
            drm_format_modifier_count: 1,
            p_drm_format_modifiers: &modifier.value,
            ..Default::default()
        };

        self.create_image(
            width,
            height,
            (format.raw(), 0),
            VK_IMAGE_USAGE_TRANSFER_DST_BIT,
            from_ref(&modifiers).cast(),
        )?;

        let mut req = MemoryRequirements::default();

        // SAFETY: query the live image before allocating dedicated exportable memory.
        unsafe {
            (self.functions.image_req)(self.dev.device(), self.image, &mut req);
        }

        let export = ExportMemoryAllocateInfo {
            handle_types: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
            ..Default::default()
        };

        self.image_memory(req, from_ref(&export).cast())
    }

    /// Copy `pixels` into a new host transfer source buffer.
    fn stage_pixels(&mut self, width: u32, height: u32, pixels: &[u8]) -> Result<()> {
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(PACKED_RGB_BYTES_PER_PIXEL));
        if bytes != Some(pixels.len()) {
            return Err(Error::other("invalid AR24 pixels"));
        }

        self.host_buffer(pixels.len(), VK_BUFFER_USAGE_TRANSFER_SRC_BIT)?;

        // SAFETY: the fresh coherent mapping covers the checked input length and
        // is private to this work until submission.
        unsafe {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                self.host
                    .as_ref()
                    .expect("the host buffer was created above")
                    .pixels
                    .cast(),
                pixels.len(),
            );
        }

        Ok(())
    }

    fn bind_export_image(&self) -> Result<()> {
        // SAFETY: this image and its dedicated allocation belong to the same device.
        unsafe {
            check(
                (self.functions.bind_image)(self.dev.device(), self.image, self.image_mem, 0),
                "vkBindImageMemory",
            )
        }
    }

    /// Record a full image write and release the image to a foreign consumer.
    fn record_fill(
        &self,
        functions: &ProducerFns,
        width: u32,
        height: u32,
        content: Content,
        reused: bool,
    ) {
        let range = record::color_subresource_range();
        let init = ImageMemoryBarrier {
            src_queue_family_index: if reused {
                VK_QUEUE_FAMILY_FOREIGN_EXT
            } else {
                VK_QUEUE_FAMILY_IGNORED
            },
            dst_queue_family_index: if reused {
                self.dev.family()
            } else {
                VK_QUEUE_FAMILY_IGNORED
            },
            old_layout: if reused {
                VK_IMAGE_LAYOUT_GENERAL
            } else {
                VK_IMAGE_LAYOUT_UNDEFINED
            },
            new_layout: WRITE_LAYOUT,
            dst_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            image: self.image,
            subresource_range: range,
            ..Default::default()
        };

        let release = ImageMemoryBarrier {
            src_queue_family_index: self.dev.family(),
            dst_queue_family_index: VK_QUEUE_FAMILY_FOREIGN_EXT,
            old_layout: WRITE_LAYOUT,
            new_layout: VK_IMAGE_LAYOUT_GENERAL,
            src_access_mask: VK_ACCESS_TRANSFER_WRITE_BIT,
            dst_access_mask: VK_ACCESS_NONE,
            ..init
        };

        // SAFETY: memory is bound and recording has started. The transfer covers
        // the full image and the source buffer, when used, holds all its pixels.
        unsafe {
            let init_stages = record::Stages {
                source: VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                destination: VK_PIPELINE_STAGE_TRANSFER_BIT,
            };

            self.pipeline_barrier(init_stages, None, &init);

            match content {
                Content::Solid(color) => {
                    (functions.clear)(self.cmd, self.image, WRITE_LAYOUT, &color, 1, &range);
                }
                Content::Pixels(_) => {
                    let region = record::full_image_region(width, height);
                    (functions.upload)(self.cmd, self.buffer, self.image, WRITE_LAYOUT, 1, &region);
                }
            }

            let release_stages = record::Stages {
                source: VK_PIPELINE_STAGE_TRANSFER_BIT,
                destination: VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
            };

            self.pipeline_barrier(release_stages, None, &release);
        }
    }
}

/// Export the image memory as a dma-buf and query each
/// memory plane's `(offset, stride)`.
fn export_planes(
    work: &Work,
    functions: &ProducerFns,
    modifier: Modifier,
) -> Result<(OwnedFd, Vec<(u64, u32)>)> {
    let dev = &work.dev;
    let get = MemoryGetFdInfoKHR {
        memory: work.image_mem,
        handle_type: VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT,
        ..Default::default()
    };

    let mut raw = -1;

    // SAFETY: the allocation requested dma-buf export; success transfers a new fd.
    let fd = unsafe {
        check(
            (functions.memory_fd)(dev.device(), &get, &mut raw),
            "vkGetMemoryFdKHR",
        )?;
        OwnedFd::from_raw_fd(raw)
    };

    let mut planes = Vec::new();

    for index in 0..modifier.planes {
        let subresource = ImageSubresource {
            aspect_mask: VK_IMAGE_ASPECT_MEMORY_PLANE_0_BIT_EXT << index,
            ..Default::default()
        };

        let mut layout = SubresourceLayout::default();

        // SAFETY: query a modifier memory plane within the advertised count.
        unsafe {
            (functions.layout)(dev.device(), work.image, &subresource, &mut layout);
        }

        let stride = layout.row_pitch.try_into().map_err(Error::other)?;
        planes.push((layout.offset, stride));
    }

    Ok((fd, planes))
}
