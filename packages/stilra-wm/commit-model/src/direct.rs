//! A client buffer may back both a committed surface and an outstanding frame.
//!
//! Direct present keeps the client buffer instead of copying it, so readers that
//! still need pixels (frame dumps, window capture, leaving direct present) read
//! them here, at their own cost, never on the commit path. GPU dma-bufs, leased only
//! while a KMS plane shows them, have no CPU view: leaving the plane imports them
//! through the Vulkan copier (`State::restore_lease`).

use std::os::fd::AsFd;
use std::sync::atomic::Ordering;
use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::dmabuf::{Access, sync_end, sync_start};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::{dmabuf::Image, shm::Buffer};

pub struct DirectPresent {
    resource: WlBuffer,
}

impl DirectPresent {
    #[inline]
    pub fn from_resource(buffer: &WlBuffer) -> Option<Self> {
        buffer.data::<Buffer>().map(|_| Self::hold(buffer))
    }

    #[inline]
    pub fn hold(buffer: &WlBuffer) -> Self {
        // Dma-buf releases follow `Surface::dma`, which keeps the leased buffer current.
        if let Some(shm) = buffer.data::<Buffer>() {
            shm.uses.fetch_add(1, Ordering::Relaxed);
        }

        Self {
            resource: buffer.clone(),
        }
    }

    /// Keep the submitted resource available to backends that import native buffers.
    #[inline]
    pub fn buffer(&self) -> &WlBuffer {
        &self.resource
    }

    #[inline]
    pub fn shm(&self) -> &Buffer {
        self.buffer().data::<Buffer>().expect("an shm lease")
    }

    pub fn fault(&self) {
        let message = if self.is_shm() {
            "unreadable shm buffer"
        } else {
            "unreadable dma-buffer"
        };

        self.resource.post_error(0u32, message);
    }
}

impl Clone for DirectPresent {
    fn clone(&self) -> Self {
        Self::hold(&self.resource)
    }
}

impl Drop for DirectPresent {
    fn drop(&mut self) {
        let Some(shm) = self.resource.data::<Buffer>() else {
            return;
        };

        if shm.uses.fetch_sub(1, Ordering::AcqRel) == 1 && self.resource.is_alive() {
            self.resource.release();
        }
    }
}

/// A pixel of a source image.
#[derive(Clone, Copy, Default)]
pub struct Pixel {
    pub x: usize,
    pub y: usize,
}

/// Readable view of a leased client image.
pub struct Source<'a> {
    map: &'a Mapping,
    /// Keep a recovered shm view (or its failure) for this source's entire read.
    pub recovery: std::io::Result<Option<Mapping>>,
    /// Byte offset of the first pixel in `map`.
    offset: usize,
    stride: usize,
    pub width: i32,
    pub height: i32,
    pub alpha: bool,
    /// Set for dma-bufs: CPU reads must sit between `DMA_BUF_IOCTL_SYNC` calls.
    dmabuf: Option<&'a Image>,
}

impl<'a> Source<'a> {
    /// Shm buffers, and dma-bufs wm can read with the CPU in their natural row order.
    pub fn of(buffer: &'a WlBuffer) -> Option<Self> {
        if let Some(shm) = buffer.data::<Buffer>() {
            return Some(Self {
                map: &shm.map,
                recovery: shm.map.recovery_mapping(&*shm.file),
                offset: shm.offset,
                stride: shm.stride,
                width: shm.w,
                height: shm.h,
                alpha: shm.alpha,
                dmabuf: None,
            });
        }

        let image = buffer
            .data::<Image>()
            .filter(|image| !image.inverted && image.yuv.is_none() && !image.half_float())?;

        Some(Self {
            map: image.map.as_ref()?,
            recovery: Ok(None),
            offset: image.offset,
            stride: image.stride,
            width: image.width,
            height: image.height,
            alpha: image.format[0] == b'A',
            dmabuf: Some(image),
        })
    }

    /// Copy `rows` rows of `width` bytes, starting at pixel `from`, into `dst`.
    ///
    /// Returns false when the rectangle does not fit or the client memory is unreadable.
    pub fn copy_rows(
        &self,
        from: Pixel,
        dst: &mut [u8],
        dst_stride: usize,
        width: usize,
        rows: usize,
    ) -> bool {
        let Ok(recovery) = &self.recovery else {
            return false;
        };
        let map = recovery.as_ref().unwrap_or(self.map);

        if let Some(image) = self.dmabuf
            && sync_start(image.fd.as_fd(), Access::Read).is_err()
        {
            return false;
        }

        let offset = self.offset + from.y * self.stride + from.x * 4;
        let copied = map.copy_rows(offset, self.stride, dst, dst_stride, width, rows);
        let ended = self
            .dmabuf
            .is_none_or(|image| sync_end(image.fd.as_fd(), Access::Read).is_ok());

        if copied
            && ended
            && let Some(image) = self.dmabuf
        {
            image.normalize_channels(dst, dst_stride, width, rows);
        }

        copied && ended
    }
}

impl DirectPresent {
    /// Lease a dma-buf; shm buffers use `from_resource`. GPU dma-bufs are leased only
    /// while a KMS plane shows them (`State::retain_candidate`).
    #[inline]
    pub fn from_dmabuf(buffer: &WlBuffer) -> Option<Self> {
        buffer.data::<Image>()?;

        Some(Self::hold(buffer))
    }

    /// CPU view of the leased pixels; `None` for GPU dma-bufs.
    #[inline]
    pub fn source(&self) -> Option<Source<'_>> {
        Source::of(self.buffer())
    }

    /// A dma-buf without a CPU view: readers import it with the Vulkan copier.
    pub fn is_gpu(&self) -> bool {
        BufferInfo::of(self.buffer()).is_none_or(|info| !info.readable)
    }

    pub fn ten_bit(&self) -> bool {
        BufferInfo::of(self.buffer()).is_some_and(|info| info.ten_bit)
    }

    #[inline]
    pub fn is_shm(&self) -> bool {
        self.buffer().data::<Buffer>().is_some()
    }
}

/// Size and format of a shm or dma-buf client buffer, readable or not.
pub struct BufferInfo {
    pub width: i32,
    pub height: i32,
    pub alpha: bool,
    pub ten_bit: bool,
    /// The CPU can read the pixels: shm, or a system-memory dma-buf.
    pub readable: bool,
}

impl BufferInfo {
    pub fn of(buffer: &WlBuffer) -> Option<Self> {
        // Metadata predicates must not open a recovery view or touch pixels.
        if let Some(shm) = buffer.data::<Buffer>() {
            return Some(Self {
                width: shm.w,
                height: shm.h,
                alpha: shm.alpha,
                ten_bit: shm.ten_bit,
                readable: true,
            });
        }

        // Y'CbCr buffers are decoded to RGB on import, never presented as they are.
        let image = buffer.data::<Image>().filter(|image| image.yuv.is_none())?;

        Some(Self {
            width: image.width,
            height: image.height,
            alpha: image.alpha(),
            ten_bit: image.ten_bit(),
            readable: !image.inverted && image.map.is_some(),
        })
    }
}
