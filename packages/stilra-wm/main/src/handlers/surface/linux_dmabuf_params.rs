use super::*;
use params::Error;
#[cfg(feature = "unit-tests")]
#[path = "linux_dmabuf_params/bounds_tests.rs"]
mod bounds_tests;
#[path = "linux_dmabuf_params/requests.rs"]
mod requests;
#[cfg(feature = "unit-tests")]
#[path = "linux_dmabuf_params/test_image.rs"]
mod test_image;
use std::{
    io::{Seek, SeekFrom},
    os::fd::OwnedFd,
    sync::{Arc, Mutex},
};

use stilra_sys::memory::Mapping;
use stilra_sys_dmabuf::dmabuf;

/// Whether DRM `format` is half-float RGB, which only the Vulkan renderer reads.
pub(crate) fn is_half_float(format: &[u8; 4]) -> bool {
    matches!(format, b"AB4H" | b"XB4H")
}

#[derive(Debug, PartialEq, Eq)]
enum LinearMap {
    Udmabuf,
    CpuFallback,
    None,
}

fn linear_map_mode(
    format: &[u8; 4],
    exporter: &str,
    modifier: u64,
    software_flow: bool,
    cpu_fallback: bool,
    is_yuv: bool,
) -> LinearMap {
    if is_half_float(format) || modifier != 0 {
        return LinearMap::None;
    }

    if exporter == "udmabuf" && !software_flow {
        LinearMap::Udmabuf
    } else if cpu_fallback && !is_yuv {
        LinearMap::CpuFallback
    } else {
        LinearMap::None
    }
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

pub(super) type Account = Arc<std::sync::atomic::AtomicUsize>;
struct Descriptor(Account);
impl Drop for Descriptor {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) struct Plane {
    permit: Descriptor,
    pub(super) fd: OwnedFd,
    pub(super) offset: u32,
    pub(super) stride: u32,
    pub(super) modifier: u64,
}

pub(super) struct Planes(Mutex<Slots>, Account);
impl Planes {
    pub(super) fn new(account: Account) -> Self {
        Self(Mutex::default(), account)
    }
}

#[derive(Default)]
struct Slots {
    planes: [Option<Plane>; 4],
    used: bool,
}

pub(crate) struct Image {
    pub(super) metadata: Vec<Plane>,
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
    pub yuv: Option<super::yuv::Yuv>,
}

impl Image {
    pub(crate) fn alpha(&self) -> bool {
        self.yuv.is_none() && self.format[0] == b'A'
    }

    /// Half-float RGB (`XB4H`/`AB4H`): eight bytes per pixel, sampled in place
    /// only. No CPU reader reads these bytes; pixel readers use a ten-bit copy.
    pub(crate) fn half_float(&self) -> bool {
        is_half_float(&self.format)
    }

    /// Ten-bit surface pixels: packed `XR30`/`AR30`, a decoded 10-bit Y'CbCr
    /// format, or the ten-bit copy of a half-float buffer.
    pub(crate) fn ten_bit(&self) -> bool {
        match &self.yuv {
            Some(yuv) => yuv.format.bit_depth() == 10,
            None => self.format[2] == b'3' || self.half_float(),
        }
    }

    /// Each memory plane as (fd, offset, stride), first plane first.
    pub(crate) fn memory_planes(
        &self,
    ) -> impl Iterator<Item = (std::os::fd::BorrowedFd<'_>, u32, u32)> {
        let first = (self.fd.as_fd(), self.offset as u32, self.stride as u32);
        let rest = self
            .metadata
            .iter()
            .map(|plane| (plane.fd.as_fd(), plane.offset, plane.stride));

        std::iter::once(first).chain(rest)
    }
}

impl Slots {
    fn add(
        &mut self,
        index: u32,
        plane: Plane,
        formats: &[([u8; 4], u64, u32)],
    ) -> Result<(), Error> {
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

    fn create(
        &mut self,
        (width, height): (i32, i32),
        fourcc: u32,
        flags: WEnum<params::Flags>,
        cpu_fallback: bool,
        formats: &[([u8; 4], u64, u32)],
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

        let exporter = match dmabuf::exporter_name(fd.as_fd()) {
            Ok(name) => name,
            Err(_) if dmabuf::export_sync_file(fd.as_fd(), dmabuf::Access::Read).is_ok() => {
                "unknown".into()
            }
            Err(_) => return Ok(Err("descriptor is not an importable dma-buf")),
        };

        let Ok(size) = fd.seek(SeekFrom::End(0)) else {
            return Ok(Err("cannot query dma-buf size"));
        };

        if plane.modifier == 0 && end > size {
            return Err(Error::OutOfBounds);
        }

        if flags.contains(params::Flags::Interlaced) {
            return Ok(Err("interlaced dma-bufs are unsupported"));
        }

        // Lavapipe exports LINEAR through udmabuf. The private copier flow
        // selects node zero to exercise GPU import of those images.
        let software_flow =
            stilra_sys::test_var!("WM_COPY_FLOW_NODE").as_deref() == Some("0".as_ref());

        // Half-float buffers have no CPU reader; keeping `map: None` routes them
        // to the Vulkan sampler / PQ copy path instead of a blank placeholder.
        let mut map = match linear_map_mode(
            &format,
            &exporter,
            plane.modifier,
            software_flow,
            cpu_fallback,
            yuv_format.is_some(),
        ) {
            LinearMap::Udmabuf => {
                let mapping = dmabuf::map_system_memory(
                    fd.as_fd(),
                    usize::try_from(end).map_err(|_| Error::OutOfBounds)?,
                );

                match mapping {
                    Ok(mapping) => Some(mapping),
                    // Y'CbCr falls back to the renderer or the copier, like GPU memory.
                    Err(_) if yuv_format.is_some() => None,
                    Err(_) => return Ok(Err("cannot map system-memory dma-buf")),
                }
            }
            LinearMap::CpuFallback => {
                let length = usize::try_from(end).map_err(|_| Error::OutOfBounds)?;
                Mapping::new(&fd, length).ok()
            }
            LinearMap::None => None,
        };

        // Every advertised Y'CbCr buffer is accepted: system memory decodes on
        // the CPU, GPU memory is sampled by the renderer or copied to the host.
        let yuv = match yuv_format {
            Some(format) => {
                match super::yuv::Yuv::attach(format, (width, height), &metadata, &mut map)? {
                    Ok(yuv) => Some(yuv),
                    Err(message) => return Ok(Err(message)),
                }
            }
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

impl Dispatch<wl_buffer::WlBuffer, Image> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &wl_buffer::WlBuffer,
        _: wl_buffer::Request,
        _: &Image,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }

    fn destroyed(
        state: &mut Self,
        _: wayland_server::backend::ClientId,
        buffer: &wl_buffer::WlBuffer,
        _: &Image,
    ) {
        state.forget_dmabuf_import(buffer);
    }
}
