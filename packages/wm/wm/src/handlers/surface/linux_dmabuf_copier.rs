use super::{FORMATS, Feedback, Image, feedback};
use std::{io, os::fd::AsFd, rc::Rc};
use stilra_sys_vulkan::vk::{
    Device, Format,
    external::{Copy, HostBuffer, ImageSize, Plane},
};

use wayland_server::Resource;

/// The device format of an advertised fourcc. Y'CbCr formats copy plane by
/// plane; the host copy holds the planes tightly packed, in order.
pub(crate) fn format(bytes: [u8; 4]) -> Format {
    Format::from_fourcc(bytes).expect("advertised format")
}

#[derive(Default)]
pub(crate) struct Copier {
    tried: bool,
    device: Option<Rc<Device>>,
    pub(super) feedback: Option<Feedback>,
    pub(super) linear: Option<super::Shared>,
    pub(super) listeners: Vec<feedback::ZwpLinuxDmabufFeedbackV1>,
}

impl Copier {
    pub(super) fn unavailable(&self) -> bool {
        self.tried && self.device.is_none()
    }

    pub(super) fn available_feedback(&self) -> Option<&Feedback> {
        self.device.as_ref().and(self.feedback.as_ref())
    }

    pub(crate) fn lost(&mut self) {
        if self.device.take().is_some()
            && self.feedback.is_some()
            && let Some(linear) = &self.linear
        {
            for obj in &self.listeners {
                linear.send(obj.clone());
            }
        }
    }

    /// Allows opening again after a loss; `prepare` re-advertises the modifiers.
    pub(crate) fn reset(&mut self) {
        if self.device.is_none() {
            self.tried = false;
        }
    }

    /// Opens the device now so clients see its modifiers from the first bind.
    /// The Vulkan renderer samples those dma-bufs without a copy, so no first
    /// copy would open it; the copier stays their fallback.
    pub(crate) fn prepare(&mut self, gpu: Option<&crate::gpu::Renderer>) {
        if !self.tried {
            let _ = self.open(gpu.map(|g| g.core.device().clone()));
        }
    }

    /// `shared` is the renderer's device; without one (software renderer) the
    /// copier opens its own.
    fn open(&mut self, shared: Option<Rc<Device>>) -> io::Result<()> {
        self.tried = true;

        let device = match shared {
            Some(device) => device,
            None => Rc::new(Device::open(super::device_number()?)?),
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

        if formats.len() > FORMATS.len() {
            let feedback = Feedback::with_formats(formats)?;

            for obj in &self.listeners {
                if obj.is_alive() {
                    feedback.send(obj.clone());
                }
            }

            self.feedback = Some(feedback);
        }

        self.device = Some(device);

        Ok(())
    }

    pub(super) fn start(
        &mut self,
        image: &Image,
        previous: Option<HostBuffer>,
        poll: &stilra_sys::event::Poll,
        gpu: Option<&crate::gpu::Renderer>,
    ) -> Option<Copy> {
        let copy = self.copy(image, previous, gpu).ok()?;
        poll.watch(copy.completion(), super::fence::TOKEN).ok()?;
        Some(copy)
    }

    fn copy(
        &mut self,
        image: &Image,
        previous: Option<HostBuffer>,
        gpu: Option<&crate::gpu::Renderer>,
    ) -> io::Result<Copy> {
        if !self.tried {
            self.open(gpu.map(|g| g.core.device().clone()))?;
        }

        let device = self
            .device
            .as_ref()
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

        let result = crate::gpu::lost::check(crate::gpu::lost::Point::Copy).and_then(|_| {
            device.copy_dmabuf_reusing(
                ImageSize {
                    width: image.width as u32,
                    height: image.height as u32,
                },
                format(image.format),
                image.modifier,
                &planes[..1 + image.metadata.len()],
                previous,
            )
        });

        if result
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::BrokenPipe)
        {
            self.lost();
        }

        result
    }
}
