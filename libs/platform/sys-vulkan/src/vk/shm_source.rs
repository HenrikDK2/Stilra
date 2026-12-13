//! Client wl_shm pages imported as transfer sources.
//!
//! A udmabuf over a client buffer (`stilra_sys::shm_dmabuf`) becomes a Vulkan buffer, so
//! a commit is one GPU copy of its damage from the client's pages into the surface
//! texture: no CPU copy and no staging. Buffers have no row pitch rule, unlike
//! linear images, so any stride that is a multiple of four pixels bytes qualifies.
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::upload::Uploads;
use super::{QuadPipelines, check};
use std::io::{Error, Result};
use std::os::fd::{AsRawFd, BorrowedFd, IntoRawFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;
/// `VK_IMAGE_ASPECT_COLOR_BIT`.
const IMAGE_ASPECT_COLOR: u32 = 0x1;
/// `VK_IMAGE_LAYOUT_GENERAL`.
const IMAGE_LAYOUT_GENERAL: u32 = 1;
/// `VK_EXTERNAL_MEMORY_HANDLE_TYPE_DMA_BUF_BIT_EXT`.
const DMA_BUF: u32 = 0x200;
/// `VK_EXTERNAL_MEMORY_FEATURE_IMPORTABLE_BIT`.
const FEATURE_IMPORTABLE: u32 = 0x4;

/// A dma-buf imported as a transfer-source buffer. Clones are cheap; the canvas
/// keeps one until each frame that copied from it completes.
#[derive(Clone)]
pub struct ShmSource(Rc<Imported>);

struct Imported {
    graphics: Rc<QuadPipelines>,
    buffer: Handle,
    memory: Handle,
    len: u64,
}

impl ShmSource {
    /// Imported bytes.
    pub fn len(&self) -> u64 {
        self.0.len
    }

    pub fn is_empty(&self) -> bool {
        self.0.len == 0
    }
}

impl Drop for Imported {
    fn drop(&mut self) {
        let device = self.graphics.device.device;
        let functions = &self.graphics.functions;

        // SAFETY: the canvas holds a clone until submissions using the buffer finish.
        // Missing handles are null. Freeing the memory closes the imported dma-buf.
        unsafe {
            (functions.destroy_buffer)(device, self.buffer, null());
            (functions.free_memory)(device, self.memory, null());
        }
    }
}

impl Canvas {
    /// Imports `len` bytes of `dmabuf` as a transfer source. Fails when the device
    /// cannot import dma-bufs into buffers; callers then copy on the CPU.
    pub fn import_shm_source(&self, dmabuf: BorrowedFd<'_>, len: u64) -> Result<ShmSource> {
        let graphics = self.target.graphics.clone();
        let device = &graphics.device;

        if !device.copy_supported {
            return Err(Error::other("dma-buf import unsupported"));
        }

        let query = PhysicalDeviceExternalBufferInfo {
            usage: BUFFER_USAGE_TRANSFER_SRC,
            handle_type: DMA_BUF,
            ..Default::default()
        };

        let mut caps = ExternalBufferProperties::default();

        // SAFETY: live physical device; the output is writable storage.
        unsafe {
            (device.instance.functions.external_buffer)(device.physical, &query, &mut caps);
        }

        if caps.external_memory_properties.external_memory_features & FEATURE_IMPORTABLE == 0 {
            return Err(Error::other("dma-buf buffer import unsupported"));
        }

        let external = ExternalMemoryBufferCreateInfo {
            handle_types: DMA_BUF,
            ..Default::default()
        };

        let info = BufferCreateInfo {
            p_next: from_ref(&external).cast(),
            size: len,
            usage: BUFFER_USAGE_TRANSFER_SRC,
            ..Default::default()
        };

        let fds = FdImportFns::load(device.instance.functions.device_proc, device.device)?;
        let mut imported = Imported {
            graphics: graphics.clone(),
            buffer: null_mut(),
            memory: null_mut(),
            len,
        };

        let mut requirements = MemoryRequirements::default();
        let mut types = MemoryFdPropertiesKHR::default();
        // Vulkan owns the descriptor it imports; the caller keeps its own.
        let file = dmabuf.try_clone_to_owned()?;

        // SAFETY: the external memory extensions are enabled with `copy_supported`;
        // the descriptor is live and the outputs are writable storage.
        unsafe {
            check(
                (graphics.functions.create_buffer)(
                    device.device,
                    &info,
                    null(),
                    &mut imported.buffer,
                ),
                "vkCreateBuffer",
            )?;
            (graphics.functions.buffer_requirements)(
                device.device,
                imported.buffer,
                &mut requirements,
            );
            check(
                (fds.fd_props)(device.device, DMA_BUF, file.as_raw_fd(), &mut types),
                "vkGetMemoryFdPropertiesKHR",
            )?;
        }

        if requirements.size > len {
            return Err(Error::other("buffer exceeds dma-buf size"));
        }

        let import = ImportMemoryFdInfoKHR {
            handle_type: DMA_BUF,
            fd: file.as_raw_fd(),
            ..Default::default()
        };

        requirements.memory_type_bits &= types.memory_type_bits;
        requirements.size = len;
        imported.memory =
            graphics.allocate_memory_preferred(requirements, 0, 0, from_ref(&import).cast())?;
        let _ = file.into_raw_fd();

        // SAFETY: compatible imported memory, retained until buffer destruction.
        unsafe {
            check(
                (graphics.functions.bind_buffer)(
                    device.device,
                    imported.buffer,
                    imported.memory,
                    0,
                ),
                "vkBindBufferMemory",
            )?;
        }

        Ok(ShmSource(Rc::new(imported)))
    }
}

impl Uploads<'_> {
    /// Copies `rect` of texture `id` on the GPU straight from `source`, whose rows
    /// start `offset` bytes in and lie `stride` bytes apart. Returns false, recording
    /// nothing, when the layout cannot be copied or the texture is not 32-bit.
    pub fn write_shm(
        &mut self,
        id: u32,
        rect: Area,
        source: &ShmSource,
        offset: usize,
        stride: usize,
    ) -> Result<bool> {
        let canvas = &mut self.canvas;
        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        let (width, height, _) = texture.dimensions;
        // The last byte read, when the rect's origin is in the image and nothing wraps.
        let end = usize::try_from(rect.x)
            .ok()
            .zip(usize::try_from(rect.y).ok());
        let end = end.and_then(|(x, y)| {
            let right = x.checked_add(rect.width as usize)?.checked_mul(4)?;
            let last = y.checked_add(rect.height as usize)?.checked_sub(1)?;

            last.checked_mul(stride)?
                .checked_add(offset)?
                .checked_add(right)
        });

        if texture.pixel_bytes != 4
            || !stride.is_multiple_of(4)
            || !offset.is_multiple_of(4)
            || rect.width == 0
            || rect.height == 0
            || rect.x < 0
            || rect.y < 0
            || (rect.x as u32)
                .checked_add(rect.width)
                .is_none_or(|right| right > width)
            || (rect.y as u32)
                .checked_add(rect.height)
                .is_none_or(|bottom| bottom > height)
            || (stride / 4) < rect.width as usize
            || end.is_none_or(|end| end as u64 > source.len())
        {
            return Ok(false);
        }

        canvas.retired_sources.push(source.clone());
        let texture = &canvas.textures[&id];

        canvas.before_upload();

        let copy = BufferImageCopy {
            buffer_offset: (offset + rect.y as usize * stride + rect.x as usize * 4) as u64,
            buffer_row_length: (stride / 4) as u32,
            image_subresource: ImageSubresourceLayers {
                aspect_mask: IMAGE_ASPECT_COLOR,
                layer_count: 1,
                ..Default::default()
            },
            image_offset: Offset3D {
                x: rect.x,
                y: rect.y,
                z: 0,
            },
            image_extent: Extent3D {
                width: rect.width,
                height: rect.height,
                depth: 1,
            },
            ..Default::default()
        };

        // SAFETY: the region is in bounds of the imported pages and the texture. The
        // canvas retains both until the submission completes.
        unsafe {
            (canvas.target.graphics.functions.upload)(
                canvas.slot.command,
                source.0.buffer,
                texture.image(canvas.recording),
                IMAGE_LAYOUT_GENERAL,
                1,
                &copy,
            )
        };

        canvas
            .commits
            .stats
            .pinned(id, rect.width as usize * rect.height as usize * 4);

        Ok(true)
    }
}
