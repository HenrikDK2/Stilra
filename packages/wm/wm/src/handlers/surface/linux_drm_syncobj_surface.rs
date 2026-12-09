//! Requests of a surface's `wp_linux_drm_syncobj_surface_v1`: stage acquire and
//! release points for the next commit.
use super::{Point, surface};
use crate::handlers::*;
use wayland_server::protocol::wl_surface::WlSurface;

impl Dispatch<surface::WpLinuxDrmSyncobjSurfaceV1, WlSurface> for State {
    fn request(
        wm: &mut Self,
        _: &Client,
        obj: &surface::WpLinuxDrmSyncobjSurfaceV1,
        req: surface::Request,
        wl: &WlSurface,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        crate::handlers::pending::note(wm, obj, req.opcode());
        let state = wm
            .surface_mut(wl)
            .filter(|target| target.obj.is_alive())
            .and_then(|target| target.sync.as_mut())
            .filter(|state| state.object.as_ref() == Some(obj));

        let Some(state) = state else {
            if !matches!(req, surface::Request::Destroy) {
                obj.post_error(surface::Error::NoSurface, "the surface was destroyed");
            }

            return;
        };

        match req {
            surface::Request::SetAcquirePoint {
                timeline,
                point_hi,
                point_lo,
            } => state.pending.acquire = Point::new(&timeline, point_hi, point_lo),
            surface::Request::SetReleasePoint {
                timeline,
                point_hi,
                point_lo,
            } => state.pending.release = Point::new(&timeline, point_hi, point_lo),
            surface::Request::Destroy => state.forget(),
            _ => {}
        }
    }

    fn destroyed(
        wm: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &surface::WpLinuxDrmSyncobjSurfaceV1,
        wl: &WlSurface,
    ) {
        if let Some(state) = wm
            .surface_mut(wl)
            .and_then(|target| target.sync.as_mut())
            .filter(|state| state.object.as_ref() == Some(obj))
        {
            state.forget();
        }
    }
}
