//! Client wl_shm pages imported as transfer sources.
//!
//! A udmabuf over a client buffer (`stilra_sys_dmabuf::shm_dmabuf`) becomes a Vulkan buffer, so
//! a commit is one GPU copy of its damage from the client's pages into the surface
//! texture: no CPU copy and no staging. Buffers have no row pitch rule, unlike
//! linear images, so any stride that is a multiple of four pixels bytes qualifies.
use super::canvas::{Area, Canvas};
use super::ffi::*;
use super::upload::Uploads;
use super::upload_region::imported_copy_region;
use super::{QuadPipelines, check};
use std::io::{Error, Result};
use std::os::fd::{AsRawFd, BorrowedFd, IntoRawFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;
use stilra_sys_dmabuf::shm_route::{Cause, Step};

/// `VK_BUFFER_USAGE_TRANSFER_SRC_BIT`.
const BUFFER_USAGE_TRANSFER_SRC: u32 = 0x1;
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
            super::alloc_tag::release(self.memory);
            (functions.free_memory)(device, self.memory, null());
        }
    }
}

/// A failed import: the failing step with its errno, and the error to report.
pub struct ShmFailure {
    pub cause: Cause,
    pub error: Error,
}

/// The errno a failed Vulkan result stands for in a [`Cause`].
pub(super) fn vk_errno(code: i32) -> i32 {
    /// `VK_ERROR_OUT_OF_HOST_MEMORY`, `VK_ERROR_OUT_OF_DEVICE_MEMORY`.
    const OUT_OF_MEMORY: [i32; 2] = [-1, -2];
    const DEVICE_LOST: i32 = -4;
    /// `VK_ERROR_INVALID_EXTERNAL_HANDLE`.
    const INVALID_EXTERNAL_HANDLE: i32 = -1_000_072_003;

    match code {
        code if OUT_OF_MEMORY.contains(&code) => 12,
        DEVICE_LOST => 19,
        INVALID_EXTERNAL_HANDLE => 22,
        _ => 5,
    }
}

/// The failure a test switch injects at `step` (`WM_TEST_SHM_IMPORT_FAULT`); never in shipped builds.
fn injected(step: Step) -> std::result::Result<(), ShmFailure> {
    match stilra_sys_dmabuf::shm_route::fault::fault(step) {
        Some(errno) => Err(fail(step, errno, "injected import fault")),
        None => Ok(()),
    }
}

/// `check` of a Vulkan call of `step`.
fn vk(code: i32, call: &str, step: Step) -> std::result::Result<(), ShmFailure> {
    check(code, call).map_err(|error| ShmFailure {
        cause: Cause::new(step, vk_errno(code)),
        error,
    })
}

/// A failure that is no Vulkan result: `errno` stands for it.
fn fail(step: Step, errno: i32, message: &str) -> ShmFailure {
    ShmFailure {
        cause: Cause::new(step, errno),
        error: Error::other(message.to_owned()),
    }
}

/// Cached dma-buf transfer-source capability check and `vkGetMemoryFdPropertiesKHR`.
pub(super) type ShmImportCache =
    std::sync::OnceLock<std::result::Result<FdImportFns, (i32, &'static str)>>;

impl super::Device {
    /// Returns cached `vkGetMemoryFdPropertiesKHR` after confirming dma-buf
    /// transfer-source buffer import is supported by this device.
    fn shm_import(&self) -> std::result::Result<&FdImportFns, ShmFailure> {
        /// `ENOTSUP`.
        const UNSUPPORTED: i32 = 95;

        let cached = self.shm_import.get_or_init(|| {
            if !self.copy_supported {
                return Err((UNSUPPORTED, "no dma-buf import"));
            }

            let query = PhysicalDeviceExternalBufferInfo {
                usage: BUFFER_USAGE_TRANSFER_SRC,
                handle_type: DMA_BUF,
                ..Default::default()
            };
            let mut caps = ExternalBufferProperties::default();

            // SAFETY: live physical device; the output is writable storage.
            unsafe {
                (self.instance.functions.external_buffer)(self.physical, &query, &mut caps);
            }

            if caps.external_memory_properties.external_memory_features & FEATURE_IMPORTABLE == 0 {
                return Err((UNSUPPORTED, "no buffer import"));
            }

            FdImportFns::load(self.instance.functions.device_proc, self.device)
                .map_err(|_| (0, "missing vkGetMemoryFdPropertiesKHR"))
        });

        cached
            .as_ref()
            .map_err(|&(errno, message)| fail(Step::VkCaps, errno, message))
    }
}

impl Canvas {
    /// Imports `len` bytes of `dmabuf` as a transfer source. Fails when the device
    /// cannot import dma-bufs into buffers; callers then copy on the CPU.
    pub fn import_shm_source(&self, dmabuf: BorrowedFd<'_>, len: u64) -> Result<ShmSource> {
        self.import_shm_step(dmabuf, len)
            .map_err(|failure| failure.error)
    }

    /// [`Self::import_shm_source`] naming the failing step and its errno.
    pub fn import_shm_step(
        &self,
        dmabuf: BorrowedFd<'_>,
        len: u64,
    ) -> std::result::Result<ShmSource, ShmFailure> {
        let graphics = self.target.graphics.clone();
        let device = &graphics.device;

        injected(Step::VkCaps)?;

        let fds = device.shm_import()?;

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

        let mut imported = Imported {
            graphics: graphics.clone(),
            buffer: null_mut(),
            memory: null_mut(),
            len,
        };

        let mut requirements = MemoryRequirements::default();
        let mut types = MemoryFdPropertiesKHR::default();
        // Vulkan owns the descriptor it imports; the caller keeps its own.
        let file = dmabuf.try_clone_to_owned().map_err(|error| ShmFailure {
            cause: Cause::of(&error, Step::FdProps),
            error,
        })?;

        injected(Step::ImageCreate)?;

        // SAFETY: the external memory extensions are enabled with `copy_supported`;
        // the descriptor is live and the outputs are writable storage.
        unsafe {
            vk(
                (graphics.functions.create_buffer)(
                    device.device,
                    &info,
                    null(),
                    &mut imported.buffer,
                ),
                "vkCreateBuffer",
                Step::ImageCreate,
            )?;
            (graphics.functions.buffer_requirements)(
                device.device,
                imported.buffer,
                &mut requirements,
            );
            injected(Step::FdProps)?;
            vk(
                (fds.fd_props)(device.device, DMA_BUF, file.as_raw_fd(), &mut types),
                "vkGetMemoryFdPropertiesKHR",
                Step::FdProps,
            )?;
        }

        injected(Step::MemoryType)?;

        if requirements.size > len {
            return Err(fail(Step::MemoryType, 22, "buffer exceeds dma-buf size"));
        }

        let import = ImportMemoryFdInfoKHR {
            handle_type: DMA_BUF,
            fd: file.as_raw_fd(),
            ..Default::default()
        };

        requirements.memory_type_bits &= types.memory_type_bits;
        requirements.size = len;
        injected(Step::Allocate)?;
        imported.memory = graphics.allocate_imported(requirements, from_ref(&import).cast())?;
        let _ = file.into_raw_fd();

        injected(Step::Bind)?;

        // SAFETY: compatible imported memory, retained until buffer destruction.
        unsafe {
            vk(
                (graphics.functions.bind_buffer)(
                    device.device,
                    imported.buffer,
                    imported.memory,
                    0,
                ),
                "vkBindBufferMemory",
                Step::Bind,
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
        if !Rc::ptr_eq(canvas.device(), &source.0.graphics.device) {
            return Err(Error::other(
                "shared-memory source belongs to another Vulkan device",
            ));
        }
        let texture = canvas
            .textures
            .get(&id)
            .ok_or_else(|| Error::other("unknown texture"))?;
        if texture.pixel_bytes != 4 {
            return Ok(false);
        }
        let Some(copy) =
            imported_copy_region(rect, texture.logical_size(), source.len(), offset, stride)
        else {
            return Ok(false);
        };
        let Some(copy) = texture.place(copy) else {
            return Ok(true);
        };

        canvas.retired_sources.push(source.clone());
        let texture = &canvas.textures[&id];

        canvas.before_upload();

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

#[cfg(test)]
mod tests {
    use super::vk_errno;

    #[test]
    fn vulkan_results_map_to_errnos() {
        assert_eq!(vk_errno(-1), 12);
        assert_eq!(vk_errno(-2), 12);
        assert_eq!(vk_errno(-4), 19);
        assert_eq!(vk_errno(-1_000_072_003), 22);
        assert_eq!(vk_errno(-3), 5);
    }

    #[test]
    fn shm_import_populates_device_cache_once() {
        let Ok(device) = super::super::Device::open(0) else {
            return eprintln!("skipped: no Vulkan device");
        };
        assert!(device.shm_import.get().is_none());
        let first = device.shm_import().is_ok();
        assert!(device.shm_import.get().is_some());
        let second = device.shm_import().is_ok();
        assert_eq!(first, second);
    }
}
