//! Asynchronous copies of packed RGB dma-bufs, including modifier metadata planes.
use super::{Device, Format, check, ffi::*};
use crate::dmabuf::{Access, export_sync_file, import_sync_file};
use std::io::{Error, Result};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, FromRawFd, IntoRawFd, OwnedFd};
use std::ptr::{from_ref, null, null_mut};
use std::rc::Rc;
mod host;
pub use host::HostBuffer;
mod memory;
#[cfg(any(test, feature = "flow-client"))]
pub mod producer;
mod record;
#[cfg(test)]
mod tests;

/// Dimensions of a packed RGB image.
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

/// One modifier memory plane. Packed RGB planes must describe the same dma-buf.
pub struct Plane<'a> {
    pub fd: BorrowedFd<'a>,
    pub offset: u64,
    pub stride: u32,
}

/// Keeps imported resources alive. Dropping pending work waits for its submission.
pub struct Copy {
    work: Work,
    completion: OwnedFd,
    stride: usize,
    len: usize,
}

impl Copy {
    /// Keep only the host destination for the next submission. Pending copies
    /// retain all resources until their fence completes.
    pub fn recycle(mut self) -> Option<HostBuffer> {
        if !crate::dmabuf::sync_file_ready(self.completion()).ok()? {
            return None;
        }
        Some(HostBuffer {
            device: self.work.dev.clone(),
            buffer: std::mem::replace(&mut self.work.buffer, null_mut()),
            memory: std::mem::replace(&mut self.work.buffer_mem, null_mut()),
            mapping: self.work.host.take(),
            destroy: self.work.f.destroy_buffer,
            free: self.work.f.free,
            len: self.len,
        })
    }

    /// Watch for readability with event::Poll.
    pub fn completion(&self) -> BorrowedFd<'_> {
        self.completion.as_fd()
    }

    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Returns None while pending. The device never writes the destination again.
    pub fn pixels(&self) -> Result<Option<&[u8]>> {
        let w = &self.work;
        if !crate::dmabuf::sync_file_ready(self.completion())? {
            return Ok(None);
        }
        // SAFETY: copy covers len initialized bytes; mapping and completed allocation outlive borrow.
        Ok(Some(unsafe {
            std::slice::from_raw_parts(w.host.as_ref().unwrap().pixels.cast(), self.len)
        }))
    }
}

struct Work {
    dev: Rc<Device>,
    f: CopyFns,
    image: Handle,
    image_mem: Handle,
    buffer: Handle,
    buffer_mem: Handle,
    host: Option<host::Mapping>,
    cmd: Handle,
    fence: Handle,
    incoming: Handle,
    outgoing: Handle,
    pending: bool,
}

impl Work {
    fn new(dev: &Rc<Device>) -> Result<Self> {
        if !dev.copy_supported {
            return Err(Error::other("external copy unsupported"));
        }
        Ok(Self {
            dev: Rc::clone(dev),
            f: CopyFns::load(dev.instance.f.device_proc, dev.device)?,
            image: null_mut(),
            image_mem: null_mut(),
            buffer: null_mut(),
            buffer_mem: null_mut(),
            host: None,
            cmd: null_mut(),
            fence: null_mut(),
            incoming: null_mut(),
            outgoing: null_mut(),
            pending: false,
        })
    }

    fn begin(&mut self) -> Result<()> {
        let d = &self.dev;
        let alloc = CommandBufferAllocateInfo {
            command_pool: d.pool,
            command_buffer_count: 1,
            ..Default::default()
        };
        // SAFETY: pool belongs to this single-threaded device; work owns the new command buffer.
        unsafe {
            check(
                (d.f.allocate)(d.device, &alloc, &mut self.cmd),
                "vkAllocateCommandBuffers",
            )?;
            check(
                (d.f.begin)(self.cmd, &CommandBufferBeginInfo::default()),
                "vkBeginCommandBuffer",
            )
        }
    }

    fn submit(&mut self, wait: Option<OwnedFd>) -> Result<OwnedFd> {
        let d = &self.dev;
        let export = ExportSemaphoreCreateInfo {
            handle_types: 16,
            ..Default::default()
        };
        let signal = SemaphoreCreateInfo {
            p_next: from_ref(&export).cast(),
            ..Default::default()
        };
        let mut info = SubmitInfo {
            command_buffer_count: 1,
            p_command_buffers: &self.cmd,
            signal_semaphore_count: 1,

            ..Default::default()
        };
        // SAFETY: command recording finished, objects retained through completion. Temporary fd
        // payload ownership transfers only on successful import. All submit pointers live here.
        unsafe {
            check((d.f.end)(self.cmd), "vkEndCommandBuffer")?;
            if let Some(fd) = wait {
                check(
                    (d.f.semaphore)(
                        d.device,
                        &SemaphoreCreateInfo::default(),
                        null(),
                        &mut self.incoming,
                    ),
                    "vkCreateSemaphore",
                )?;
                let import = ImportSemaphoreFdInfoKHR {
                    semaphore: self.incoming,
                    flags: 1,
                    handle_type: 16,
                    fd: fd.as_raw_fd(),
                    ..Default::default()
                };
                check((self.f.import)(d.device, &import), "vkImportSemaphoreFdKHR")?;
                let _ = fd.into_raw_fd();
                info.wait_semaphore_count = 1;
                info.p_wait_semaphores = &self.incoming;
                info.p_wait_dst_stage_mask = &0x10000; // ALL_COMMANDS, including ownership acquire
            }
            check(
                (d.f.semaphore)(d.device, &signal, null(), &mut self.outgoing),
                "vkCreateSemaphore",
            )?;
            check(
                (d.f.fence)(
                    d.device,
                    &FenceCreateInfo::default(),
                    null(),
                    &mut self.fence,
                ),
                "vkCreateFence",
            )?;
            info.p_signal_semaphores = &self.outgoing;
            check((d.f.submit)(d.queue, 1, &info, self.fence), "vkQueueSubmit")?;
            self.pending = true;
            let mut fd = -1;
            let get = SemaphoreGetFdInfoKHR {
                semaphore: self.outgoing,
                handle_type: 16,
                ..Default::default()
            };
            check((d.f.export)(d.device, &get, &mut fd), "vkGetSemaphoreFdKHR")?;
            if fd < 0 {
                return Err(Error::other("missing sync_file"));
            }
            Ok(OwnedFd::from_raw_fd(fd))
        }
    }
}

impl Device {
    /// Import modifier planes of one packed RGB allocation and publish an implicit read fence.
    pub fn copy_dmabuf(
        self: &Rc<Self>,
        width: u32,
        height: u32,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
    ) -> Result<Copy> {
        self.copy_dmabuf_reusing(ImageSize { width, height }, format, modifier, planes, None)
    }

    /// Reuse a completed copy's host allocation when the device and byte count match.
    pub fn copy_dmabuf_reusing(
        self: &Rc<Self>,
        size: ImageSize,
        format: Format,
        modifier: u64,
        planes: &[Plane<'_>],
        previous: Option<HostBuffer>,
    ) -> Result<Copy> {
        let ImageSize { width, height } = size;
        let stride = width as usize * 4;
        let len = stride
            .checked_mul(height as usize)
            .filter(|n| *n > 0 && *n <= isize::MAX as usize)
            .ok_or_else(|| Error::other("invalid copy dimensions"))?;
        let mut w = Work::new(self)?;
        let (fd, wait) = w.import(width, height, format, modifier, planes)?;
        if let Some(mut old) =
            previous.filter(|old| Rc::ptr_eq(self, &old.device) && old.len == len)
        {
            std::mem::swap(&mut w.buffer, &mut old.buffer);
            std::mem::swap(&mut w.buffer_mem, &mut old.memory);
            w.host = old.mapping.take();
        } else {
            w.host_buffer(len, 2)?;
        }
        w.begin()?;
        w.record_copy(width, height);
        let completion = w.submit(Some(wait))?;
        import_sync_file(fd, Access::Read, completion.as_fd())?;
        Ok(Copy {
            work: w,
            completion,
            stride,
            len,
        })
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let d = &self.dev;
        // SAFETY: wait before destroying submitted work, including on post-submit errors.
        // Destroy functions accept null handles. Freeing memory implicitly unmaps it.
        unsafe {
            if self.pending {
                (self.f.wait)(d.device, 1, &self.fence, 1, u64::MAX);
            }
            if !self.cmd.is_null() {
                (self.f.free_cmd)(d.device, d.pool, 1, &self.cmd);
            }
            (d.f.drop_fence)(d.device, self.fence, null());
            for sem in [self.incoming, self.outgoing] {
                (d.f.drop_semaphore)(d.device, sem, null());
            }
            (self.f.destroy_image)(d.device, self.image, null());
            (self.f.destroy_buffer)(d.device, self.buffer, null());
            for mem in [self.image_mem, self.buffer_mem] {
                (self.f.free)(d.device, mem, null());
            }
        }
    }
}
