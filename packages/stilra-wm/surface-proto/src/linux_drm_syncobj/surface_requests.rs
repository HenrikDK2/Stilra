//! Requests of a surface's `wp_linux_drm_syncobj_surface_v1`: stage acquire and
//! release points for the next commit.
use super::{Timeline, surface, timeline};
use crate::user_data::Data;
use std::sync::Arc;
use wayland_server::protocol::wl_surface::WlSurface;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, Resource};
use wm_state::State;
use wm_window::syncobj::Point;

impl Dispatch<surface::WpLinuxDrmSyncobjSurfaceV1, Data<WlSurface>> for State {
    fn request(
        wm: &mut Self,
        _: &Client,
        obj: &surface::WpLinuxDrmSyncobjSurfaceV1,
        req: surface::Request,
        wl: &Data<WlSurface>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        wm_dispatch_base::pending::note(wm, obj, wl, req.opcode());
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
            } => state.pending.acquire = client_point(&timeline, point_hi, point_lo),
            surface::Request::SetReleasePoint {
                timeline,
                point_hi,
                point_lo,
            } => state.pending.release = client_point(&timeline, point_hi, point_lo),
            surface::Request::Destroy => state.forget(),
            _ => {}
        }
    }

    fn destroyed(
        wm: &mut Self,
        _: wayland_server::backend::ClientId,
        obj: &surface::WpLinuxDrmSyncobjSurfaceV1,
        wl: &Data<WlSurface>,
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

impl Dispatch<timeline::WpLinuxDrmSyncobjTimelineV1, Data<Option<Arc<Timeline>>>> for State {
    fn request(
        wm: &mut Self,
        _: &Client,
        obj: &timeline::WpLinuxDrmSyncobjTimelineV1,
        req: timeline::Request,
        data: &Data<Option<Arc<Timeline>>>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        wm_dispatch_base::pending::note(wm, obj, data, req.opcode());
    }

    fn destroyed(
        wm: &mut Self,
        client: wayland_server::backend::ClientId,
        _: &timeline::WpLinuxDrmSyncobjTimelineV1,
        data: &Data<Option<Arc<Timeline>>>,
    ) {
        if data.is_some() {
            wm.sync.release.syncobj.release_timeline(&client);
        }
    }
}

/// The point a client names on one of its imported timelines.
fn client_point(
    timeline: &timeline::WpLinuxDrmSyncobjTimelineV1,
    high: u32,
    low: u32,
) -> Option<Point> {
    let timeline = timeline.data::<Data<Option<Arc<Timeline>>>>()?.0.clone()?;

    Some(Point::new(
        timeline,
        (u64::from(high) << 32) | u64::from(low),
    ))
}
