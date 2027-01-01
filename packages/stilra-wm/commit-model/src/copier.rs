//! The host copier of client dma-bufs: its selected device and the table it lets clients see.

use crate::{
    feedback::{Feedback, Shared, Watch},
    readback::Readback,
};
use std::{io, os::fd::AsFd, rc::Rc};
use stilra_sys_vulkan_device::{Device, format::Format};
use stilra_sys_vulkan_import::external::{
    Copy, DmabufCopy as _, DmabufSource, HostBuffer, ImageSize, Plane,
};
use wayland_protocols::wp::linux_dmabuf::zv1::server::zwp_linux_dmabuf_feedback_v1 as feedback;
use wm_buffer::dmabuf::{FORMATS, HALF_FLOAT, Image};
use wm_gpu::options::device_number;

mod selection;
pub use selection::Selected;

/// The device format of an advertised fourcc. Y'CbCr formats copy plane by
/// plane; the host copy holds the planes tightly packed, in order.
#[must_use]
pub fn format(bytes: [u8; 4]) -> Format {
    Format::from_fourcc(bytes).expect("advertised format")
}

pub struct Copier<D = Device> {
    tried: bool,
    selected: Option<Selected<D>>,
    accepted: Option<Shared>,
    pub linear: Option<Shared>,
    pub listeners: Vec<feedback::ZwpLinuxDmabufFeedbackV1>,
    /// Surface feedback objects that may gain a SCANOUT tranche.
    pub watches: Vec<Watch>,
}

impl<D> Default for Copier<D> {
    fn default() -> Self {
        Self {
            tried: false,
            selected: None,
            accepted: None,
            linear: None,
            listeners: Vec::new(),
            watches: Vec::new(),
        }
    }
}

impl Copier {
    /// Opens the device now so clients see its modifiers from the first bind.
    /// The Vulkan renderer samples those dma-bufs without a copy, so no first
    /// copy would open it; the copier stays their fallback.
    pub fn prepare(&mut self, gpu: Option<&Rc<Device>>) {
        drop(self.prepare_with(|| Self::open(gpu.cloned())));
    }

    /// Reconsiders the copier after the hardware renderer has returned.
    pub fn replace(&mut self, gpu: Option<&Rc<Device>>) {
        drop(self.reconsider_with(|| Self::open(gpu.cloned())));
    }

    /// True when another selected device can retry a failed old-device copy.
    pub fn copy_failed(&mut self, copy: &Readback) -> bool {
        self.failed_device(copy.device())
    }

    /// `shared` is the renderer's device; without one (software renderer) the
    /// copier opens its own.
    fn open(shared: Option<Rc<Device>>) -> io::Result<Selected<Device>> {
        let shared_renderer = shared.is_some();
        let device = match shared {
            Some(device) => device,
            None => Rc::new(Device::open(device_number()?)?),
        };

        let mut formats = FORMATS.to_vec();

        // Tiled modifiers only where the copier imports them: it is the
        // fallback of every GPU buffer the renderer does not sample.
        for &(fourcc, _, _) in FORMATS {
            for modifier in device.copy_modifiers(format(fourcc))? {
                if modifier.value != 0 {
                    formats.push((fourcc, modifier.value, modifier.planes));
                }
            }
        }

        // Half-float RGB only where the Vulkan renderer composes: it samples
        // them in place and nothing else reads them. The copier never copies them.
        if shared_renderer {
            for &(fourcc, _, _) in HALF_FLOAT {
                for modifier in device.modifiers(format(fourcc))? {
                    if modifier.importable && modifier.planes == 1 {
                        formats.push((fourcc, modifier.value, 1));
                    }
                }
            }
        }

        let feedback = (formats.len() > FORMATS.len())
            .then(|| Feedback::with_formats(formats).map(std::sync::Arc::new))
            .transpose()?;

        Ok(Selected { device, feedback })
    }

    pub fn start(
        &mut self,
        image: &Image,
        previous: Option<HostBuffer>,
        poll: &stilra_sys::event::Poll,
        gpu: Option<&Rc<Device>>,
        wait_for_writes: bool,
    ) -> Option<Readback> {
        // Eight-byte pixels have no host reader; the renderer's ten-bit copy serves.
        if image.half_float() {
            return None;
        }

        let copy = self
            .copy(image, previous, gpu, wait_for_writes)
            .inspect_err(|error| stilra_log::warn!("dmabuf", "start host copy: {error}"))
            .ok()?;
        Readback::watch(copy, poll)
            .inspect_err(|error| stilra_log::warn!("dmabuf", "watch host copy: {error}"))
            .ok()
    }

    pub fn copy(
        &mut self,
        image: &Image,
        previous: Option<HostBuffer>,
        gpu: Option<&Rc<Device>>,
        wait_for_writes: bool,
    ) -> io::Result<Copy> {
        self.prepare_with(|| Self::open(gpu.cloned()))?;

        let device = self
            .selected
            .as_ref()
            .map(|selected| selected.device.clone())
            .ok_or_else(|| io::Error::other("copier unavailable"))?;
        let first = Plane {
            fd: image.fd.as_fd(),
            offset: image.offset as u64,
            stride: image.stride as u32,
        };

        let mut planes = std::array::from_fn::<_, 4, _>(|_| Plane { ..first });

        for (slot, meta) in planes[1..].iter_mut().zip(&image.metadata) {
            *slot = Plane {
                fd: meta.fd.as_fd(),
                offset: meta.offset.into(),
                stride: meta.stride,
            };
        }

        let result = wm_gpu::lost::check(wm_gpu::lost::Point::Copy).and_then(|_| {
            device.copy_dmabuf_reusing(
                DmabufSource {
                    size: ImageSize {
                        width: image.width as u32,
                        height: image.height as u32,
                    },
                    format: format(image.format),
                    modifier: image.modifier,
                    planes: &planes[..1 + image.metadata.len()],
                },
                previous,
                wait_for_writes,
            )
        });

        if result
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
        {
            self.failed_device(&device);
        }

        result
    }
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests assert via unwrap")]
mod tests;
