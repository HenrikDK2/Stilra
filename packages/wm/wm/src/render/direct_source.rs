//! Pixels behind a direct-present lease: a shm pool or a CPU-mappable dma-buf.
//!
//! Direct present keeps the client buffer instead of copying it, so readers that
//! still need pixels (frame dumps, window capture, leaving direct present) read
//! them here, at their own cost, never on the commit path.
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

        let image = buffer.data::<Image>().filter(|image| !image.inverted)?;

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
    /// Lease a CPU-readable dma-buf; shm buffers use `from_resource`.
    pub(crate) fn from_dmabuf(buffer: &WlBuffer) -> Option<Self> {
        buffer.data::<Image>()?;
        Source::of(buffer)?;

        Some(Self::hold(buffer))
    }

    pub(crate) fn source(&self) -> Source<'_> {
        Source::of(self.buffer()).expect("leases hold readable buffers")
    }

    pub(crate) fn is_shm(&self) -> bool {
        self.buffer().data::<Buffer>().is_some()
    }
}

impl State {
    /// Path the backend would take for `buffer`. Dma-bufs present directly only on
    /// backends that read them without a copy on the frame path (headless, KMS planes).
    pub(crate) fn lease_path(&self, buffer: &WlBuffer) -> PresentPath {
        if let Some(shm) = buffer.data::<Buffer>() {
            (self.direct_target)(shm)
        } else if self.direct_dmabuf {
            PresentPath::Direct
        } else {
            PresentPath::Compose
        }
    }
}
