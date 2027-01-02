//! Client dma-buf plane import and fence staging for [`Scanout`].
use crate::scanout::Refused;
use crate::scanout::import;
use std::os::fd::{AsFd, AsRawFd};
use wayland_server::Resource;
use wm_core_api::layout::Rect;
use wm_kms_scanout::scanout::caps::KmsPlane;
use wm_kms_scanout::scanout::device::Device;
use wm_kms_scanout::scanout::request::Shown;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scanout_model::scanout::Key;
use wm_scanout_model::scanout::Scanout;
use wm_scanout_model::scanout::key_index;
use wm_state::State;
use wm_window::syncobj::SyncobjSurfaceOps as _;

/// What `plane` shows for surface `id`: its current dma-buf, imported, with the
/// acquire fence. `None` for shm buffers, which only the primary plane shows (copied
/// by the backend).
pub fn show(
    state: &State,
    scanout: &mut Scanout,
    device: &mut (impl Device + ?Sized),
    plane: &KmsPlane,
    id: u32,
) -> Result<Option<Shown>, Refused> {
    let Some(layer) = state
        .direct
        .planes
        .as_ref()
        .and_then(|planner| planner.layer(id))
    else {
        return Ok(None);
    };

    let shown = layer.rect;
    let destination = state.on_monitor(shown);
    let format = layer.format;

    let Some(surface) = state.surfaces.iter().find(|surface| surface.id == id) else {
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
