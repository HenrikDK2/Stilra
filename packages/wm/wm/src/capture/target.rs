use std::{
    fs::File,
    io,
    ops::Range,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::fs::FileExt,
    },
    sync::Arc,
};

use stilra_sys::{dmabuf, shared_mapping::SharedMapping};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_core::layout::Rect;

/// DRM fourcc of output captures: little-endian B, G, R, X bytes, like `State.frame`.
pub(crate) const XRGB8888: [u8; 4] = *b"XR24";

/// DRM fourcc of cursor captures: little-endian B, G, R, A bytes.
pub(crate) const ARGB8888: [u8; 4] = *b"AR24";

const BYTES_PER_PIXEL: usize = 4;

/// A client buffer that capture copies write into directly.
///
/// Created once per buffer and kept with its damage slot, so steady-state
/// frames neither map nor allocate.
pub(crate) struct Target {
    destination: Destination,
    offset: usize,
    stride: usize,
    /// Output pixel shown at the buffer's top-left corner.
    origin: (i32, i32),
}

enum Destination {
    /// shm pool that may shrink: positioned writes cannot fault wm when the client truncates it.
    File(Arc<File>),
    /// shm pool sealed against shrinking, mapped once.
    SealedShm(SharedMapping),
    /// Linear dma-buf, mapped once; CPU access is bracketed by DMA_BUF_IOCTL_SYNC.
    /// The buffer's own descriptor serves the ioctls, so targets add no descriptors.
    Dmabuf {
        map: SharedMapping,
        buffer: WlBuffer,
    },
}

/// Kind of buffer behind a target, as reported by `capture-format`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Shm,
    Dmabuf,
}

/// Why a buffer cannot receive the capture.
pub(crate) enum Refused {
    /// Size or format differs from the advertised constraints.
    Constraints,
    /// The buffer could not be mapped.
    Unusable,
}

impl Target {
    /// Build a target for `buffer` if it matches the constraints of `crop` in
    /// `fourcc`, [`XRGB8888`] or [`ARGB8888`].
    pub(crate) fn new(buffer: &WlBuffer, crop: Rect, fourcc: [u8; 4]) -> Result<Self, Refused> {
        let (width, height) = (crop.w, crop.h);
        let origin = (crop.x, crop.y);
        let alpha = fourcc == ARGB8888;

        if let Some(shm) = buffer.data::<crate::handlers::Buffer>() {
            if shm.w != width || shm.h != height || shm.alpha != alpha || shm.ten_bit {
                return Err(Refused::Constraints);
            }

            let end =
                shm.offset + shm.stride * (height as usize - 1) + width as usize * BYTES_PER_PIXEL;

            let destination = if stilra_sys::memory::shareable_pool(&shm.file, end) {
                SharedMapping::read_write(&*shm.file, end)
                    .map(Destination::SealedShm)
                    .map_err(|_| Refused::Unusable)?
            } else {
                Destination::File(shm.file.clone())
            };

            return Ok(Self {
                destination,
                offset: shm.offset,
                stride: shm.stride,
                origin,
            });
        }

        let Some(image) = buffer.data::<crate::handlers::linux_dmabuf::Image>() else {
            return Err(Refused::Constraints);
        };

        if image.width != width
            || image.height != height
            || image.format != fourcc
            || image.modifier != 0
            || image.inverted
        {
            return Err(Refused::Constraints);
        }

        let end =
            image.offset + image.stride * (height as usize - 1) + width as usize * BYTES_PER_PIXEL;
        let map = SharedMapping::read_write(&image.fd, end).map_err(|_| Refused::Unusable)?;

        Ok(Self {
            destination: Destination::Dmabuf {
                map,
                buffer: buffer.clone(),
            },
            offset: image.offset,
            stride: image.stride,
            origin,
        })
    }

    /// Target over a wm-owned sealed memfd mapping (a share ring slot).
    pub(crate) fn mapped(map: SharedMapping, stride: usize) -> Self {
        Self {
            destination: Destination::SealedShm(map),
            offset: 0,
            stride,
            origin: (0, 0),
        }
    }

    /// Byte offset where row 0, column 0 of a copy lands; moves a copy inside the buffer.
    pub(crate) fn set_offset(&mut self, offset: usize) {
        self.offset = offset;
    }

    /// Write `source` at absolute byte `offset` of the buffer.
    pub(crate) fn write_at(&self, offset: usize, source: &[u8]) -> io::Result<()> {
        self.write(offset, source)
    }

    pub(crate) fn kind(&self) -> Kind {
        match self.destination {
            Destination::File(_) | Destination::SealedShm(_) => Kind::Shm,
            Destination::Dmabuf { .. } => Kind::Dmabuf,
        }
    }

    /// A fence to wait for while a consumer still uses the buffer; `None` when writable now.
    pub(crate) fn busy(&self) -> io::Result<Option<OwnedFd>> {
        let Some(fd) = self.dmabuf_fd()? else {
            return Ok(None);
        };

        let fence = dmabuf::export_sync_file(fd, dmabuf::Access::Write)?;

        if dmabuf::sync_file_ready(fence.as_fd())? {
            Ok(None)
        } else {
            Ok(Some(fence))
        }
    }

    /// Open CPU access; call only after `busy` returned `None`, so it never waits.
    pub(crate) fn begin(&self) -> io::Result<()> {
        match self.dmabuf_fd()? {
            Some(fd) => dmabuf::sync_start(fd, dmabuf::Access::Write),
            None => Ok(()),
        }
    }

    pub(crate) fn end(&self) -> io::Result<()> {
        match self.dmabuf_fd()? {
            Some(fd) => dmabuf::sync_end(fd, dmabuf::Access::Write),
            None => Ok(()),
        }
    }

    /// Descriptor of a dma-buf target; `None` for shm.
    ///
    /// Fails once the client destroyed the buffer.
    fn dmabuf_fd(&self) -> io::Result<Option<BorrowedFd<'_>>> {
        let Destination::Dmabuf { buffer, .. } = &self.destination else {
            return Ok(None);
        };

        let image = buffer
            .data::<crate::handlers::linux_dmabuf::Image>()
            .ok_or_else(|| io::Error::other("capture buffer destroyed"))?;

        Ok(Some(image.fd.as_fd()))
    }

    /// Write `rows` (relative to `rect.y`) of `rect` from `frame` into the buffer.
    ///
    /// `rect` is in output pixels; the buffer shows the output from `origin`.
    pub(crate) fn write_rows(
        &self,
        frame: &[u8],
        frame_stride: usize,
        rect: Rect,
        rows: Range<usize>,
    ) -> io::Result<()> {
        let width = rect.w as usize * BYTES_PER_PIXEL;
        let column = rect.x as usize * BYTES_PER_PIXEL;
        let first = rect.y as usize + rows.start;
        let count = rows.len();
        let to_column = (rect.x - self.origin.0) as usize * BYTES_PER_PIXEL;
        let to_first = first - self.origin.1 as usize;

        // Full-width bands with matching strides are one contiguous run on both sides.
        if column == 0 && width == frame_stride && self.stride == frame_stride {
            let source = &frame[first * frame_stride..(first + count) * frame_stride];
            return self.write(self.offset + to_first * self.stride, source);
        }

        for y in 0..count {
            let from = (first + y) * frame_stride + column;
            let to = self.offset + (to_first + y) * self.stride + to_column;
            self.write(to, &frame[from..from + width])?;
        }

        Ok(())
    }

    /// Write one row of pixels starting at output pixel (`x`, `y`).
    pub(crate) fn write_span(&self, x: i32, y: i32, pixels: &[u8]) -> io::Result<()> {
        let row = (y - self.origin.1) as usize * self.stride;
        let column = (x - self.origin.0) as usize * BYTES_PER_PIXEL;

        self.write(self.offset + row + column, pixels)
    }

    fn write(&self, offset: usize, source: &[u8]) -> io::Result<()> {
        match &self.destination {
            Destination::File(file) => file.write_all_at(source, offset as u64),
            Destination::SealedShm(map) | Destination::Dmabuf { map, .. } => {
                map.write(offset, source)
            }
        }
    }
}
