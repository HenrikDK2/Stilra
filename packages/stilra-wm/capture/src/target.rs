use std::{
    io,
    ops::Range,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
};

use stilra_sys::shared_mapping::SharedMapping;
use stilra_sys_dmabuf::dmabuf;
use wayland_server::protocol::wl_buffer::WlBuffer;
use wm_core::layout::Rect;

pub use crate::client::{ClientBuffer, Dmabuf, DmabufFd, Shm};

/// DRM fourcc of output captures: little-endian B, G, R, X bytes, like `State.frame`.
pub const XRGB8888: [u8; 4] = *b"XR24";

/// DRM fourcc of cursor captures: little-endian B, G, R, A bytes.
pub const ARGB8888: [u8; 4] = *b"AR24";

const BYTES_PER_PIXEL: usize = 4;

/// A client buffer that capture copies write into directly.
///
/// Created once per buffer and kept with its damage slot, so steady-state
/// frames neither map nor allocate.
pub struct Target {
    destination: Destination,
    offset: usize,
    stride: usize,
    /// Output pixel shown at the buffer's top-left corner.
    origin: (i32, i32),
}

enum Destination {
    /// shm pool that may shrink, mapped once; writes run under a fault guard,
    /// so a client truncating it fails the copy instead of faulting wm.
    PeerShm(SharedMapping),
    /// shm pool sealed against shrinking, mapped once.
    SealedShm(SharedMapping),
    /// Linear dma-buf, mapped once; CPU access is bracketed by DMA_BUF_IOCTL_SYNC.
    /// The buffer's own descriptor serves the ioctls, so targets add no descriptors.
    Dmabuf {
        map: SharedMapping,
        buffer: WlBuffer,
        resolve: DmabufFd,
    },
}

/// Kind of buffer behind a target, as reported by `capture-format`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Shm,
    Dmabuf,
}

/// Why a buffer cannot receive the capture.
pub enum Refused {
    /// Size or format differs from the advertised constraints.
    Constraints,
    /// The buffer could not be mapped.
    Unusable,
}

impl Target {
    /// Validate constraints and compute the mapped end byte without mapping.
    pub fn check_constraints(
        buffer: ClientBuffer<'_>,
        crop: Rect,
        fourcc: [u8; 4],
        hdr_allowed: bool,
    ) -> Result<(), Refused> {
        Self::checked_end(&buffer, crop, fourcc, hdr_allowed).map(drop)
    }

    fn checked_end(
        buffer: &ClientBuffer<'_>,
        crop: Rect,
        fourcc: [u8; 4],
        hdr_allowed: bool,
    ) -> Result<usize, Refused> {
        let (width, height) = (crop.w, crop.h);
        if width <= 0 || height <= 0 {
            return Err(Refused::Constraints);
        }
        let alpha = fourcc == ARGB8888;
        let row_bytes = (width as usize)
            .checked_mul(BYTES_PER_PIXEL)
            .ok_or(Refused::Constraints)?;
        let span = |offset: usize, stride: usize| {
            if stride < row_bytes {
                return Err(Refused::Constraints);
            }
            stride
                .checked_mul(height as usize - 1)
                .and_then(|rows| rows.checked_add(row_bytes))
                .and_then(|size| offset.checked_add(size))
                .ok_or(Refused::Constraints)
        };

        match buffer {
            ClientBuffer::Shm(shm) => {
                if shm.width != width
                    || shm.height != height
                    || shm.alpha != alpha
                    || (shm.ten_bit && !hdr_allowed)
                {
                    return Err(Refused::Constraints);
                }
                span(shm.offset, shm.stride)
            }
            ClientBuffer::Dmabuf(dmabuf) => {
                if dmabuf.width != width
                    || dmabuf.height != height
                    || dmabuf.format != fourcc
                    || dmabuf.modifier != 0
                    || dmabuf.inverted
                {
                    return Err(Refused::Constraints);
                }
                span(dmabuf.offset, dmabuf.stride)
            }
            ClientBuffer::Other => Err(Refused::Constraints),
        }
    }

    /// Build a target for `buffer` if it matches the constraints of `crop` in
    /// `fourcc`, [`XRGB8888`] or [`ARGB8888`]; `hdr_allowed` also accepts an
    /// XRGB2101010 shm buffer, which the caller fills with PQ pixels.
    pub fn new(
        buffer: ClientBuffer<'_>,
        crop: Rect,
        fourcc: [u8; 4],
        hdr_allowed: bool,
    ) -> Result<Self, Refused> {
        let end = Self::checked_end(&buffer, crop, fourcc, hdr_allowed)?;
        let origin = (crop.x, crop.y);

        match buffer {
            ClientBuffer::Shm(shm) => {
                let sealed = stilra_sys::memory::shareable_pool(shm.file, end);
                let map =
                    SharedMapping::read_write(shm.file, end).map_err(|_| Refused::Unusable)?;

                let destination = if sealed {
                    Destination::SealedShm(map)
                } else {
                    Destination::PeerShm(map)
                };

                Ok(Self {
                    destination,
                    offset: shm.offset,
                    stride: shm.stride,
                    origin,
                })
            }
            ClientBuffer::Dmabuf(dmabuf) => {
                let map =
                    SharedMapping::read_write(dmabuf.fd, end).map_err(|_| Refused::Unusable)?;

                Ok(Self {
                    destination: Destination::Dmabuf {
                        map,
                        buffer: dmabuf.buffer.clone(),
                        resolve: dmabuf.resolve,
                    },
                    offset: dmabuf.offset,
                    stride: dmabuf.stride,
                    origin,
                })
            }
            ClientBuffer::Other => Err(Refused::Constraints),
        }
    }

    /// Target over a wm-owned sealed memfd mapping (a share ring slot).
    pub fn mapped(map: SharedMapping, stride: usize) -> Self {
        Self {
            destination: Destination::SealedShm(map),
            offset: 0,
            stride,
            origin: (0, 0),
        }
    }

    /// Write `source` at absolute byte `offset` of the buffer.
    #[inline]
    pub fn write_at(&self, offset: usize, source: &[u8]) -> io::Result<()> {
        self.write(offset, source)
    }

    #[inline]
    pub fn kind(&self) -> Kind {
        match self.destination {
            Destination::PeerShm(_) | Destination::SealedShm(_) => Kind::Shm,
            Destination::Dmabuf { .. } => Kind::Dmabuf,
        }
    }

    /// A fence to wait for while a consumer still uses the buffer; `None` when writable now.
    pub fn busy(&self) -> io::Result<Option<OwnedFd>> {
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
    pub fn begin(&self) -> io::Result<()> {
        match self.dmabuf_fd()? {
            Some(fd) => dmabuf::sync_start(fd, dmabuf::Access::Write),
            None => Ok(()),
        }
    }

    pub fn end(&self) -> io::Result<()> {
        match self.dmabuf_fd()? {
            Some(fd) => dmabuf::sync_end(fd, dmabuf::Access::Write),
            None => Ok(()),
        }
    }

    /// Run `writes` against the buffer; on a shrinkable pool under a fault guard.
    ///
    /// `Err` when the client truncated the pool meanwhile: the target then
    /// writes into private pages and must be dropped.
    pub fn guarded(&self, writes: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let Destination::PeerShm(map) = &self.destination else {
            return writes();
        };

        let guard = map.guard()?;
        let written = writes();

        guard.finish().and(written)
    }

    /// Descriptor of a dma-buf target; `None` for shm.
    ///
    /// Fails once the client destroyed the buffer.
    fn dmabuf_fd(&self) -> io::Result<Option<BorrowedFd<'_>>> {
        let Destination::Dmabuf {
            buffer, resolve, ..
        } = &self.destination
        else {
            return Ok(None);
        };

        let fd = resolve(buffer).ok_or_else(|| io::Error::other("capture buffer destroyed"))?;

        Ok(Some(fd))
    }

    /// Write `rows` (relative to `rect.y`) of `rect` from `frame` into the buffer.
    ///
    /// `rect` is in output pixels; the buffer shows the output from `origin`.
    #[inline]
    pub fn write_rows(
        &self,
        frame: &[u8],
        frame_stride: usize,
        rect: Rect,
        rows: Range<usize>,
        shift: usize,
    ) -> io::Result<()> {
        let width = rect.w as usize * BYTES_PER_PIXEL;
        let column = rect.x as usize * BYTES_PER_PIXEL;
        let first = rect.y as usize + rows.start;
        let count = rows.len();
        let to_column = (rect.x - self.origin.0) as usize * BYTES_PER_PIXEL;
        let to_first = first - self.origin.1 as usize;
        let base = self.offset + shift;

        // Full-width bands with matching strides are one contiguous run on both sides.
        if column == 0 && width == frame_stride && self.stride == frame_stride {
            let source = &frame[first * frame_stride..(first + count) * frame_stride];
            return self.write(base + to_first * self.stride, source);
        }

        for y in 0..count {
            let from = (first + y) * frame_stride + column;
            let to = base + (to_first + y) * self.stride + to_column;
            self.write(to, &frame[from..from + width])?;
        }

        Ok(())
    }

    /// Write one row of pixels starting at output pixel (`x`, `y`).
    #[inline]
    pub fn write_span(&self, x: i32, y: i32, pixels: &[u8]) -> io::Result<()> {
        let row = (y - self.origin.1) as usize * self.stride;
        let column = (x - self.origin.0) as usize * BYTES_PER_PIXEL;

        self.write(self.offset + row + column, pixels)
    }

    /// Read one row of pixels starting at output pixel (`x`, `y`) into `pixels`.
    #[inline]
    pub fn read_span(&self, x: i32, y: i32, pixels: &mut [u8]) -> io::Result<()> {
        let row = (y - self.origin.1) as usize * self.stride;
        let column = (x - self.origin.0) as usize * BYTES_PER_PIXEL;

        match &self.destination {
            Destination::PeerShm(map)
            | Destination::SealedShm(map)
            | Destination::Dmabuf { map, .. } => map.read(self.offset + row + column, pixels),
        }
    }

    /// Drop wm's resident pages of a client shm pool once the stream idles;
    /// the next copy faults in only the pages it writes. Dma-bufs keep theirs.
    #[inline]
    pub fn discard_pages(&self) {
        if let Destination::PeerShm(map) | Destination::SealedShm(map) = &self.destination {
            map.discard_resident_pages();
        }
    }

    fn write(&self, offset: usize, source: &[u8]) -> io::Result<()> {
        match &self.destination {
            Destination::PeerShm(map)
            | Destination::SealedShm(map)
            | Destination::Dmabuf { map, .. } => map.write(offset, source),
        }
    }
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
