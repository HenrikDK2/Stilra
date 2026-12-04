//! Export AR24 images for compositor interaction flows.
use super::*;
pub enum Content<'a> {
    Solid([f32; 4]),
    Pixels(&'a [u8]),
}

pub fn export_image(
    dev: &Rc<Device>,
    modifier: super::super::Modifier,
    width: u32,
    height: u32,
    content: Content,
) -> Result<(OwnedFd, Vec<(u64, u32)>)> {
    let (capabilities, extent) = dev.image_support(44, modifier.value, 2)?;
    if capabilities & 2 == 0
        || width == 0
        || height == 0
        || width > extent.width
        || height > extent.height
        || !dev.modifier_properties(44).iter().any(|m| {
            m.drm_format_modifier == modifier.value
                && m.drm_format_modifier_plane_count == modifier.planes
                && (1..=4).contains(&modifier.planes)
        })
    {
        return Err(Error::other("unsupported export image"));
    }
    let mut w = Work::new(dev)?;
    let functions = ProducerFns::load(dev.instance.f.device_proc, dev.device)?;
    let mods = ImageDrmFormatModifierListCreateInfoEXT {
        drm_format_modifier_count: 1,
        p_drm_format_modifiers: &modifier.value,
        ..Default::default()
    };
    w.create_image(width, height, 44, 2, from_ref(&mods).cast())?;
    let mut req = MemoryRequirements::default();
    // SAFETY: query live image before allocating dedicated exportable memory.
    unsafe {
        (w.f.image_req)(dev.device, w.image, &mut req);
    }
    let export = ExportMemoryAllocateInfo {
        handle_types: 512,
        ..Default::default()
    };
    w.image_memory(req, from_ref(&export).cast())?;
    if let Content::Pixels(pixels) = &content {
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4));
        if bytes != Some(pixels.len()) {
            return Err(Error::other("invalid AR24 pixels"));
        }
        w.host_buffer(pixels.len(), 1)?;
        // SAFETY: fresh coherent mapping covers the checked input length and
        // is private to this work until submission.
        unsafe {
            std::ptr::copy_nonoverlapping(
                pixels.as_ptr(),
                w.host.as_ref().unwrap().pixels.cast(),
                pixels.len(),
            );
        }
    }
    w.begin()?;
    let range = record::color();
    let init = ImageMemoryBarrier {
        src_queue_family_index: u32::MAX,
        dst_queue_family_index: u32::MAX,
        old_layout: 0,
        new_layout: 7,
        dst_access_mask: 0x1000,
        image: w.image,
        subresource_range: range,
        ..Default::default()
    };
    let release = ImageMemoryBarrier {
        src_queue_family_index: dev.family,
        dst_queue_family_index: u32::MAX - 2,
        old_layout: 7,
        new_layout: 1,
        src_access_mask: 0x1000,
        dst_access_mask: 0,
        ..init
    };
    // SAFETY: dedicated bound image; recording transitions around a full-image clear.
    unsafe {
        check(
            (w.f.bind_image)(dev.device, w.image, w.image_mem, 0),
            "vkBindImageMemory",
        )?;
        (w.f.barrier)(w.cmd, 1, 0x1000, 0, 0, null(), 0, null(), 1, &init);
        match content {
            Content::Solid(color) => (functions.clear)(w.cmd, w.image, 7, &color, 1, &range),
            Content::Pixels(_) => {
                let region = BufferImageCopy {
                    image_extent: Extent3D {
                        width,
                        height,
                        depth: 1,
                    },
                    image_subresource: ImageSubresourceLayers {
                        aspect_mask: 1,
                        layer_count: 1,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                (functions.upload)(w.cmd, w.buffer, w.image, 7, 1, &region);
            }
        }
        (w.f.barrier)(w.cmd, 0x1000, 0x2000, 0, 0, null(), 0, null(), 1, &release);
    }
    let written = w.submit(None)?;
    export_planes(&w, &functions, modifier, written)
}

fn export_planes(
    w: &Work,
    functions: &ProducerFns,
    modifier: super::super::Modifier,
    written: OwnedFd,
) -> Result<(OwnedFd, Vec<(u64, u32)>)> {
    let dev = &w.dev;
    let get = MemoryGetFdInfoKHR {
        memory: w.image_mem,
        handle_type: 512,
        ..Default::default()
    };
    let mut raw = -1;
    // SAFETY: allocation requested DMA_BUF export; success transfers a new fd.
    let fd = unsafe {
        check(
            (functions.memory_fd)(dev.device, &get, &mut raw),
            "vkGetMemoryFdKHR",
        )?;
        OwnedFd::from_raw_fd(raw)
    };
    import_sync_file(fd.as_fd(), Access::Write, written.as_fd())?;
    let mut planes = Vec::new();
    for index in 0..modifier.planes {
        let sub = ImageSubresource {
            aspect_mask: 0x80 << index,
            ..Default::default()
        };
        let mut layout = SubresourceLayout::default();
        // SAFETY: query modifier memory plane within advertised count.
        unsafe {
            (functions.layout)(dev.device, w.image, &sub, &mut layout);
        }
        planes.push((
            layout.offset,
            layout.row_pitch.try_into().map_err(Error::other)?,
        ));
    }
    Ok((fd, planes))
}
