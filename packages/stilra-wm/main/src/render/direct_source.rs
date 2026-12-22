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

use std::os::fd::AsFd;
use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::dmabuf::{Access, sync_end, sync_start};

use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};

/// Readable view of a leased client image.
pub(crate) struct Source<'a> {
    map: &'a Mapping,
    /// Keep a recovered shm view (or its failure) for this source's entire read.
    recovery: std::io::Result<Option<Mapping>>,
    /// Byte offset of the first pixel in `map`.
    offset: usize,
    stride: usize,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) alpha: bool,
    /// Set for dma-bufs: CPU reads must sit between `DMA_BUF_IOCTL_SYNC` calls.
    dmabuf: Option<&'a Image>,
}

impl<'a> Source<'a> {
    /// Shm buffers, and dma-bufs wm can read with the CPU in their natural row order.
    pub(crate) fn of(buffer: &'a WlBuffer) -> Option<Self> {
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
        let Ok(recovery) = &self.recovery else {
            return false;
        };
        let map = recovery.as_ref().unwrap_or(self.map);

        if let Some(image) = self.dmabuf
            && sync_start(image.fd.as_fd(), Access::Read).is_err()
        {
            return false;
        }

        let offset = self.offset + y * self.stride + x * 4;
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
        BufferInfo::of(self.buffer()).is_none_or(|info| !info.readable)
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

impl State {
    /// Path the backend would take for `buffer`. Dma-bufs present directly only on
    /// backends that read them without a copy on the frame path (headless, KMS planes).
    pub(crate) fn lease_path(&self, buffer: &WlBuffer) -> PresentPath {
        if self.drawn_output().transform != stilra_scale::Transform::Normal {
            PresentPath::Compose
        } else if let Some(shm) = buffer.data::<Buffer>() {
            (self.direct.target)(shm)
        } else if self.direct.cpu_dmabuf {
            PresentPath::Direct
        } else {
            PresentPath::Compose
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;
    use std::{hint::black_box, os::unix::fs::FileExt};

    #[stilra_unit::test]
    fn a_source_keeps_its_view_until_a_later_read_attempt() {
        let (display, state, _client) = crate::backend::kms::cursor_state();
        let client = state.surfaces[1].obj.client().unwrap();
        let resource = client
            .create_resource::<WlBuffer, _, State>(
                &display.handle(),
                1,
                Buffer::test_shm(&client, 4, 2),
            )
            .unwrap();
        let buffer = resource.data::<Buffer>().unwrap();
        let attachment = DirectPresent::from_resource(&resource).unwrap();
        let metadata = || {
            let info = BufferInfo::of(&resource).unwrap();
            (
                info.width,
                info.height,
                info.alpha,
                info.ten_bit,
                info.readable,
                attachment.is_gpu(),
            )
        };
        let expected = (4, 2, false, false, true, false);
        assert_eq!(metadata(), expected);
        let original = Source::of(&resource).unwrap();
        assert!(original.recovery.as_ref().unwrap().is_none());
        buffer.file.set_len(0).unwrap();
        assert!(!buffer.map.read_image(0, 16, 16, 2, |bytes| {
            black_box(bytes[0]);
        }));
        buffer.file.write_all_at(&[83; 32], 0).unwrap();
        assert_eq!(metadata(), expected);
        assert!(!original.copy_rows((0, 0), &mut [19; 32], 16, 16, 2));

        let recovered = Source::of(&resource).unwrap();
        let map = recovered.recovery.as_ref().unwrap().as_ref().unwrap();
        assert!(map.read_image(0, 16, 16, 2, |bytes| assert_eq!(bytes, [83; 32])));
        buffer.file.set_len(0).unwrap();
        assert!(!map.read_image(0, 16, 16, 2, |bytes| {
            black_box(bytes[0]);
        }));
        buffer.file.write_all_at(&[61; 32], 0).unwrap();
        assert_eq!(metadata(), expected);
        assert!(!recovered.copy_rows((0, 0), &mut [19; 32], 16, 16, 2));
        let later = Source::of(&resource).unwrap();
        let map = later.recovery.as_ref().unwrap().as_ref().unwrap();
        assert!(map.read_image(0, 16, 16, 2, |bytes| assert_eq!(bytes, [61; 32])));
    }
}
