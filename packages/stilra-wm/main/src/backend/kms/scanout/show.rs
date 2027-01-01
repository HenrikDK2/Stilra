//! Client dma-buf plane import and fence staging for [`Scanout`].
use super::{Device, Key, KmsPlane, Refused, Scanout, import, key_index, request::Shown};
use crate::commit::syncobj::SyncobjSurfaceOps as _;
use crate::state::State;
use std::os::fd::{AsFd, AsRawFd};
use wayland_server::Resource;
use wm_core::layout::Rect;

impl State {
    /// What `plane` shows for surface `id`: its current dma-buf, imported, with the
    /// acquire fence. `None` for shm buffers, which only the primary plane shows (copied
    /// by the backend).
    pub(super) fn show(
        &self,
        scanout: &mut Scanout,
        device: &mut (impl Device + ?Sized),
        plane: &KmsPlane,
        id: u32,
    ) -> Result<Option<Shown>, Refused> {
        let Some(layer) = self
            .direct
            .planes
            .as_ref()
            .and_then(|planner| planner.layer(id))
        else {
            return Ok(None);
        };

        let shown = layer.rect;
        let destination = self.on_monitor(shown);
        let format = layer.format;

        let Some(surface) = self.surfaces.iter().find(|surface| surface.id == id) else {
            return Ok(None);
        };

        let Some(buffer) = surface.dma.current.as_ref().filter(|_| layer.dmabuf) else {
            return Ok(None);
        };

        let Some(image) = buffer.data::<wm_buffer::dmabuf::Image>() else {
            return Ok(None);
        };

        let fb = scanout
            .imports
            .fb(device, buffer, &import::fb_source(image), &scanout.request)
            .map_err(|_| Refused(plane.slot, Some(id), format))?;

        let origin = surface.buffer_rect();
        let source = Rect::new(
            shown.x - origin.x,
            shown.y - origin.y,
            destination.w,
            destination.h,
        );

        let fence = import::acquire_fence(image.fd.as_fd(), surface.shown_acquire(), plane.fence)
            .map_err(|_| Refused(plane.slot, Some(id), format))?;

        let fence_fd = fence.as_ref().map(AsRawFd::as_raw_fd);
        scanout.fences.extend(fence);

        scanout.keys[key_index(plane.slot)] = Some(Key {
            plane: plane.id,
            surface: Some(id),
            format,
            source,
            destination,
        });

        Ok(Some(Shown {
            fb,
            source,
            destination,
            fence: fence_fd,
        }))
    }
}
