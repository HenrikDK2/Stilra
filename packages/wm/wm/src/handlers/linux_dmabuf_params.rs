use super::*;
use params::{Error, Request, ZwpLinuxBufferParamsV1};
use std::{
    io::{Seek, SeekFrom},
    os::fd::OwnedFd,
    sync::{Arc, Mutex},
};

use stilra_sys::{dmabuf, memory::Mapping};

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

    /// Ten-bit surface pixels: packed `XR30`/`AR30`, or a decoded 10-bit Y'CbCr format.
    pub(crate) fn ten_bit(&self) -> bool {
        match &self.yuv {
            Some(yuv) => yuv.format.bit_depth() == 10,
            None => self.format[2] == b'3',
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
        width: i32,
        height: i32,
        fourcc: u32,
        flags: WEnum<params::Flags>,
        formats: &[([u8; 4], u64, u32)],
    ) -> Result<Option<Image>, Error> {
        if std::mem::replace(&mut self.used, true) {
            return Err(Error::AlreadyUsed);
        }

        let mut planes = std::mem::take(&mut self.planes);
        let format = fourcc.to_le_bytes();

        if !FORMATS.iter().any(|&(f, _, _)| f == format) {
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

        let row = yuv_format.map_or(width as u64 * 4, |yuv| {
            yuv.row_bytes(0, width as usize) as u64
        });
        let end = u64::from(plane.offset) + u64::from(plane.stride) * height as u64;

        if plane.modifier == 0 && u64::from(plane.stride) < row {
            return Err(Error::OutOfBounds);
        }

        let mut fd = File::from(plane.fd);

        let exporter = match dmabuf::exporter_name(fd.as_fd()) {
            Ok(name) => name,
            Err(_) if dmabuf::export_sync_file(fd.as_fd(), dmabuf::Access::Read).is_ok() => {
                "unknown".into()
            }
            Err(_) => return Ok(None),
        };

        let Ok(size) = fd.seek(SeekFrom::End(0)) else {
            return Ok(None);
        };

        if plane.modifier == 0 && end > size {
            return Err(Error::OutOfBounds);
        }

        if flags.contains(params::Flags::Interlaced) {
            return Ok(None);
        }

        // Lavapipe exports LINEAR through udmabuf. The private copier flow
        // selects node zero to exercise GPU import of those images.
        let software_flow = std::env::var_os("WM_COPY_FLOW_NODE").as_deref() == Some("0".as_ref());

        let mut map = if exporter == "udmabuf" && plane.modifier == 0 && !software_flow {
            let mapping = dmabuf::map_system_memory(
                fd.as_fd(),
                usize::try_from(end).map_err(|_| Error::OutOfBounds)?,
            );

            match mapping {
                Ok(mapping) => Some(mapping),
                // Y'CbCr falls back to the renderer or the copier, like GPU memory.
                Err(_) if yuv_format.is_some() => None,
                Err(_) => return Ok(None),
            }
        } else {
            None
        };

        // Every advertised Y'CbCr buffer is accepted: system memory decodes on
        // the CPU, GPU memory is sampled by the renderer or copied to the host.
        let yuv = yuv_format
            .map(|format| super::yuv::Yuv::attach(format, (width, height), &metadata, &mut map))
            .transpose()?;

        Ok(Some(Image {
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

impl Dispatch<ZwpLinuxBufferParamsV1, Planes> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        obj: &ZwpLinuxBufferParamsV1,
        req: Request,
        data: &Planes,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let formats = state
            .copier
            .feedback
            .as_ref()
            .map_or(FORMATS, |f| &f.formats);
        let mut slots = data.0.lock().unwrap();

        let (id, result) = match req {
            Request::Add {
                fd,
                plane_idx,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
            } => {
                let order = std::sync::atomic::Ordering::Relaxed;

                if data
                    .1
                    .try_update(order, order, |n| (n < 256).then_some(n + 1))
                    .is_err()
                {
                    client.kill(
                        dh,
                        wayland_server::backend::protocol::ProtocolError {
                            code: 2,
                            object_id: 1,
                            object_interface: "wl_display".into(),
                            message: "dma-buf descriptor limit".into(),
                        },
                    );
                    return;
                }

                if let Err(error) = slots.add(
                    plane_idx,
                    Plane {
                        permit: Descriptor(data.1.clone()),
                        fd,
                        offset,
                        stride,
                        modifier: u64::from(modifier_hi) << 32 | u64::from(modifier_lo),
                    },
                    formats,
                ) {
                    obj.post_error(error, "invalid dma-buf plane")
                }
                return;
            }
            Request::Create {
                width,
                height,
                format,
                flags,
            } => (None, slots.create(width, height, format, flags, formats)),
            Request::CreateImmed {
                buffer_id,
                width,
                height,
                format,
                flags,
            } => (
                Some(buffer_id),
                slots.create(width, height, format, flags, formats),
            ),
            _ => return,
        };

        match (id, result) {
            (_, Err(error)) => obj.post_error(error, "invalid dma-buf parameters"),
            (Some(_), Ok(None)) => obj.post_error(Error::InvalidWlBuffer, "dma-buf import failed"),
            (None, Ok(None)) => obj.failed(),
            (Some(id), Ok(Some(image))) => {
                init.init(id, image);
            }
            (None, Ok(Some(image))) => {
                match client.create_resource::<wl_buffer::WlBuffer, _, State>(dh, 1, image) {
                    Ok(buffer) => obj.created(&buffer),
                    Err(_) => obj.failed(),
                }
            }
        }
    }
}
requests!(wl_buffer::WlBuffer, Image, |_s, _obj, _req, _ud, _init| {});
