//! Pixels behind a direct-present lease: a shm pool or a CPU-mappable dma-buf.
//!
//! Direct present keeps the client buffer instead of copying it, so readers that
//! still need pixels (frame dumps, window capture, leaving direct present) read
//! them here, at their own cost, never on the commit path. GPU dma-bufs, leased only
//! while a KMS plane shows them, have no CPU view: leaving the plane imports them
//! through the Vulkan copier (`State::restore_lease`).
use super::direct::{DirectPresent, PresentPath};
use crate::{
    handlers::{Buffer, linux_dmabuf::Image},
    state::State,
};

use std::os::fd::{AsFd, BorrowedFd};
use stilra_sys::{
    dmabuf::{Access, sync_end, sync_start},
    memory::Mapping,
};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Readable view of a leased client image.
pub(crate) struct Source<'a> {
    map: &'a Mapping,
    /// Byte offset of the first pixel in `map`.
    offset: usize,
    stride: usize,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) alpha: bool,
    pub(crate) ten_bit: bool,
    /// Set for dma-bufs: CPU reads must sit between `DMA_BUF_IOCTL_SYNC` calls.
    dmabuf: Option<BorrowedFd<'a>>,
}

impl<'a> Source<'a> {
    /// Shm buffers, and dma-bufs wm can read with the CPU in their natural row order.
    pub(crate) fn of(buffer: &'a WlBuffer) -> Option<Self> {
        if let Some(shm) = buffer.data::<Buffer>() {
            return Some(Self {
                map: &shm.map,
                offset: shm.offset,
                stride: shm.stride,
                width: shm.w,
                height: shm.h,
                alpha: shm.alpha,
                ten_bit: shm.ten_bit,
                dmabuf: None,
            });
        }

        let image = buffer
            .data::<Image>()
            .filter(|image| !image.inverted && image.yuv.is_none())?;

        Some(Self {
            map: image.map.as_ref()?,
            offset: image.offset,
            stride: image.stride,
            width: image.width,
            height: image.height,
            alpha: image.format[0] == b'A',
            ten_bit: image.format[2] == b'3',
            dmabuf: Some(image.fd.as_fd()),
        })
    }

    /// Copy `rows` rows of `width` bytes, starting at pixel (`x`, `y`), into `dst`.
    ///
    /// Returns false when the rectangle does not fit or the client memory is unreadable.
    pub(crate) fn copy_rows(
        &self,
        (x, y): (usize, usize),
        dst: &mut [u8],
        dst_stride: usize,
        width: usize,
        rows: usize,
    ) -> bool {
        if let Some(fd) = self.dmabuf
            && sync_start(fd, Access::Read).is_err()
        {
            return false;
        }

        let offset = self.offset + y * self.stride + x * 4;
        let copied = self
            .map
            .copy_rows(offset, self.stride, dst, dst_stride, width, rows);
        let ended = self
            .dmabuf
            .is_none_or(|fd| sync_end(fd, Access::Read).is_ok());

        copied && ended
    }
}

impl DirectPresent {
    /// Lease a dma-buf; shm buffers use `from_resource`. GPU dma-bufs are leased only
    /// while a KMS plane shows them (`State::retain_candidate`).
    pub(crate) fn from_dmabuf(buffer: &WlBuffer) -> Option<Self> {
        buffer.data::<Image>()?;

        Some(Self::hold(buffer))
    }

    /// CPU view of the leased pixels; `None` for GPU dma-bufs.
    pub(crate) fn source(&self) -> Option<Source<'_>> {
        Source::of(self.buffer())
    }

    /// A dma-buf without a CPU view: readers import it with the Vulkan copier.
    pub(crate) fn is_gpu(&self) -> bool {
        self.source().is_none()
    }

    pub(crate) fn ten_bit(&self) -> bool {
        BufferInfo::of(self.buffer()).is_some_and(|info| info.ten_bit)
    }

    pub(crate) fn is_shm(&self) -> bool {
        self.buffer().data::<Buffer>().is_some()
    }
}

/// Size and format of a shm or dma-buf client buffer, readable or not.
pub(crate) struct BufferInfo {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) alpha: bool,
    pub(crate) ten_bit: bool,
    /// The CPU can read the pixels: shm, or a system-memory dma-buf.
    pub(crate) readable: bool,
}

impl BufferInfo {
    pub(crate) fn of(buffer: &WlBuffer) -> Option<Self> {
        if let Some(source) = Source::of(buffer) {
            return Some(Self {
                width: source.width,
                height: source.height,
                alpha: source.alpha,
                ten_bit: source.ten_bit,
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
            readable: false,
        })
    }
}

impl State {
    /// Path the backend would take for `buffer`. Dma-bufs present directly only on
    /// backends that read them without a copy on the frame path (headless, KMS planes).
    pub(crate) fn lease_path(&self, buffer: &WlBuffer) -> PresentPath {
        if self.outputs[0].transform != stilra_scale::Transform::Normal {
            PresentPath::Compose
        } else if let Some(shm) = buffer.data::<Buffer>() {
            (self.direct_target)(shm)
        } else if self.direct_dmabuf {
            PresentPath::Direct
        } else {
            PresentPath::Compose
        }
    }
}
