//! Client dma-bufs: the formats offered, the checks a buffer's planes must pass, and
//! the CPU copies ([`host_copy`]) and Y'CbCr decode ([`yuv`]) for buffers the renderer
//! does not sample.
use std::{
    fs::File,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use stilra_sys::memory::Mapping;
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_buffer_params_v1 as params;
use wayland_server::WEnum;

pub use params::Error;

pub mod host_copy;
mod mapping;
#[cfg(test)]
mod tests;
pub mod yuv;

/// DRM format, modifier and number of memory planes.
pub type Format = ([u8; 4], u64, u32);

pub const FORMATS: &[Format] = &[
    (*b"XR24", 0, 1),
    (*b"AR24", 0, 1),
    (*b"XB24", 0, 1),
    (*b"AB24", 0, 1),
    (*b"XR30", 0, 1),
    (*b"AR30", 0, 1),
    (*b"XB30", 0, 1),
    (*b"AB30", 0, 1),
    // Y'CbCr: decoded on the CPU from system-memory dma-bufs (`yuv`).
    (*b"NV12", 0, 2),
    (*b"P010", 0, 2),
    (*b"YUYV", 0, 1),
    (*b"YU12", 0, 3),
];
/// Half-float RGB (scRGB when undescribed), offered only while the Vulkan
/// renderer composes (`Copier::open`): it samples them in place and no CPU
/// reader reads their eight-byte pixels, so the feedback withdraws them with
/// that renderer.
pub const HALF_FLOAT: &[Format] = &[(*b"XB4H", 0, 1), (*b"AB4H", 0, 1)];

/// Whether DRM `format` is half-float RGB, which only the Vulkan renderer reads.
pub fn is_half_float(format: &[u8; 4]) -> bool {
    matches!(format, b"AB4H" | b"XB4H")
}

fn known_format(format: &[u8; 4]) -> bool {
    FORMATS
        .iter()
        .chain(HALF_FLOAT)
        .any(|&(f, _, _)| f == *format)
}

/// Bytes one row of `width` pixels occupies in `format`.
fn row_bytes(format: &[u8; 4], yuv: Option<stilra_color::YuvFormat>, width: i32) -> u64 {
    let pixel = if is_half_float(format) { 8 } else { 4 };

    yuv.map_or(width as u64 * pixel, |yuv| {
        yuv.row_bytes(0, width as usize) as u64
    })
}

/// Plane descriptors one client keeps open.
pub type Account = Arc<AtomicUsize>;

/// Keeps one plane descriptor charged to its client.
pub struct Descriptor(Account);

impl Descriptor {
    const MAX: usize = 256;

    /// `None` when the client already keeps as many as it may.
    pub fn charge(account: &Account) -> Option<Self> {
        let order = Ordering::Relaxed;

        account
            .try_update(order, order, |n| (n < Self::MAX).then_some(n + 1))
            .is_ok()
            .then(|| Self(account.clone()))
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

pub struct Plane {
    pub permit: Descriptor,
    pub fd: OwnedFd,
    pub offset: u32,
    pub stride: u32,
    pub modifier: u64,
}

/// The planes a client added to one parameters object, and whether it made its buffer.
#[derive(Default)]
pub struct Slots {
    planes: [Option<Plane>; 4],
    used: bool,
}

pub struct Image {
    /// The memory planes after the first.
    pub metadata: Vec<Plane>,
    _permit: Descriptor,
    pub fd: File,
    pub map: Option<Mapping>,
    pub exporter: Arc<str>,
    pub format: [u8; 4],
    pub modifier: u64,
    pub offset: usize,
    pub stride: usize,
    pub width: i32,
    pub height: i32,
    pub inverted: bool,
    /// Set for Y'CbCr formats: planes mapped for the CPU decode.
    pub yuv: Option<yuv::Yuv>,
}

impl Image {
    pub fn alpha(&self) -> bool {
        self.yuv.is_none() && self.format[0] == b'A'
    }

    /// Half-float RGB (`XB4H`/`AB4H`): eight bytes per pixel, sampled in place
    /// only. No CPU reader reads these bytes; pixel readers use a ten-bit copy.
    pub fn half_float(&self) -> bool {
        is_half_float(&self.format)
    }

    /// Ten-bit surface pixels: packed `XR30`/`AR30`, a decoded 10-bit Y'CbCr
    /// format, or the ten-bit copy of a half-float buffer.
    pub fn ten_bit(&self) -> bool {
        match &self.yuv {
            Some(yuv) => yuv.format.bit_depth() == 10,
            None => self.format[2] == b'3' || self.half_float(),
        }
    }

    /// Each memory plane as (fd, offset, stride), first plane first.
    pub fn memory_planes(&self) -> impl Iterator<Item = (BorrowedFd<'_>, u32, u32)> {
        let first = (self.fd.as_fd(), self.offset as u32, self.stride as u32);
        let rest = self
            .metadata
            .iter()
            .map(|plane| (plane.fd.as_fd(), plane.offset, plane.stride));

        std::iter::once(first).chain(rest)
    }
}

impl Slots {
    /// The planes added so far.
    pub fn planes(&self) -> impl Iterator<Item = &Plane> {
        self.planes.iter().flatten()
    }

    pub fn add(&mut self, index: u32, plane: Plane, formats: &[Format]) -> Result<(), Error> {
        if self.used {
            return Err(Error::AlreadyUsed);
        }

        let slot = self.planes.get_mut(index as usize).ok_or(Error::PlaneIdx)?;

        if slot.is_some() {
            return Err(Error::PlaneSet);
        }

        if !formats
            .iter()
            .any(|&(_, modifier, _)| modifier == plane.modifier)
        {
            return Err(Error::InvalidFormat);
        }

        *slot = Some(plane);
        Ok(())
    }

    /// The buffer of the added planes. The outer error is the client's protocol error,
    /// the inner one the reason an acceptable buffer cannot be imported.
    pub fn create(
        &mut self,
        (width, height): (i32, i32),
        fourcc: u32,
        flags: WEnum<params::Flags>,
        cpu_fallback: bool,
        formats: &[Format],
    ) -> Result<Result<Image, &'static str>, Error> {
        if std::mem::replace(&mut self.used, true) {
            return Err(Error::AlreadyUsed);
        }

        let mut planes = std::mem::take(&mut self.planes);
        let format = fourcc.to_le_bytes();

        if !known_format(&format) {
            return Err(Error::InvalidFormat);
        }

        let plane = planes[0].take().ok_or(Error::Incomplete)?;
        let Some(&(_, _, count)) = formats
            .iter()
            .find(|&&(f, m, _)| (f, m) == (format, plane.modifier))
        else {
            return Err(Error::InvalidFormat);
        };
        let mut metadata = Vec::new();

        for slot in &mut planes[1..count as usize] {
            let meta = slot.take().ok_or(Error::Incomplete)?;

            if meta.modifier != plane.modifier {
                return Err(Error::InvalidFormat);
            }

            metadata.push(meta);
        }

        if planes.iter().any(Option::is_some) {
            return Err(Error::Incomplete);
        }

        if width <= 0 || height <= 0 {
            return Err(Error::InvalidDimensions);
        }

        let WEnum::Value(flags) = flags else {
            return Err(Error::InvalidFormat);
        };

        if flags.bits() & !7 != 0 {
            return Err(Error::InvalidFormat);
        }

        let yuv_format = stilra_color::YuvFormat::from_fourcc(format);

        if yuv_format.is_some() && ((width | height) & 1 != 0) {
            return Err(Error::InvalidDimensions);
        }

        let row = row_bytes(&format, yuv_format, width);
        let end = u64::from(plane.offset)
            .checked_add(u64::from(plane.stride) * height as u64)
            .ok_or(Error::OutOfBounds)?;

        if plane.modifier == 0 && u64::from(plane.stride) < row {
            return Err(Error::OutOfBounds);
        }

        let mut fd = File::from(plane.fd);
        let exporter = match mapping::inspect_dmabuf(&mut fd, plane.modifier, end)? {
            Ok(exporter) => exporter,
            Err(message) => return Ok(Err(message)),
        };

        if flags.contains(params::Flags::Interlaced) {
            return Ok(Err("interlaced dma-bufs are unsupported"));
        }

        // Lavapipe exports LINEAR through udmabuf. The private copier flow
        // selects node zero to exercise GPU import of those images.
        let software_flow =
            stilra_sys::test_var!("WM_COPY_FLOW_NODE").as_deref() == Some("0".as_ref());

        // Half-float buffers have no CPU reader; keeping `map: None` routes them
        // to the Vulkan sampler / PQ copy path instead of a blank placeholder.
        let mut map = match mapping::map_linear_plane(
            &fd,
            &format,
            (&exporter, plane.modifier, end),
            (software_flow, cpu_fallback, yuv_format.is_some()),
        )? {
            Ok(map) => map,
            Err(message) => return Ok(Err(message)),
        };

        // Every advertised Y'CbCr buffer is accepted: system memory decodes on
        // the CPU, GPU memory is sampled by the renderer or copied to the host.
        let yuv = match yuv_format {
            Some(format) => match yuv::Yuv::attach(format, (width, height), &metadata, &mut map)? {
                Ok(yuv) => Some(yuv),
                Err(message) => return Ok(Err(message)),
            },
            None => None,
        };

        Ok(Ok(Image {
            metadata,
            _permit: plane.permit,
            fd,
            map,
            exporter: exporter.into(),
            format,
            modifier: plane.modifier,
            offset: plane.offset as usize,
            stride: plane.stride as usize,
            width,
            height,
            inverted: flags.contains(params::Flags::YInvert),
            yuv,
        }))
    }
}

#[cfg(any(test, feature = "testing"))]
impl Image {
    /// Unmapped image metadata for owner tests; its file is never submitted to Vulkan.
    pub fn unmapped_for_test() -> Self {
        Self {
            metadata: Vec::new(),
            _permit: Descriptor(Arc::new(AtomicUsize::new(1))),
            fd: stilra_sys::memory::anonymous_file().expect("test dmabuf file"),
            map: None,
            exporter: "test-owner".into(),
            format: *b"XR24",
            modifier: 0,
            offset: 0,
            stride: 32,
            width: 8,
            height: 4,
            inverted: false,
            yuv: None,
        }
    }
}
