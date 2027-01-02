//! `wp_linux_drm_syncobj_manager_v1`: stages timeline points on surfaces (`commit/syncobj.rs`).
use crate::user_data::Data;
use std::os::fd::AsFd;
use stilra_sys_display::drm::syncobj::{SyncDevice, Timeline};
use wayland_protocols::wp::linux_drm_syncobj::v1::server::{
    wp_linux_drm_syncobj_manager_v1 as manager, wp_linux_drm_syncobj_surface_v1 as surface,
    wp_linux_drm_syncobj_timeline_v1 as timeline,
};
use wayland_server::{Client, DataInit, DisplayHandle, GlobalDispatch, New, Resource};
use wm_state::State;

mod surface_requests;

pub fn register(display: &DisplayHandle) {
    // Advertised only when a render node can import timeline syncobjs.
    if let Some(device) = SyncDevice::open() {
        display.create_global::<State, manager::WpLinuxDrmSyncobjManagerV1, _>(1, Data(device));
    }
}

impl GlobalDispatch<manager::WpLinuxDrmSyncobjManagerV1, Data<SyncDevice>> for State {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        new: New<manager::WpLinuxDrmSyncobjManagerV1>,
        device: &Data<SyncDevice>,
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(new, Data(device.0.clone()));
    }
}

requests!(
    manager::WpLinuxDrmSyncobjManagerV1,
    Data<SyncDevice>,
    |s, obj, req, device, init| {
        match req {
            manager::Request::GetSurface { id, surface } => {
                let sync = init.init(id, Data(surface.clone()));

                let Some(target) = s.surface_mut(&surface) else {
                    return;
                };

                let state = target.sync.get_or_insert_with(Default::default);

                if state.object.is_some() {
                    obj.post_error(
                        manager::Error::SurfaceExists,
                        "surface already has a syncobj object",
                    );
                    return;
                }

                state.object = Some(sync);
            }
            manager::Request::ImportTimeline { id, fd } => {
                let Some(client) = obj.client() else {
                    init.init(id, Data(None));
                    return;
                };

                match s
                    .sync
                    .release
                    .syncobj
                    .import_timeline_with(&client.id(), || device.import(fd.as_fd()))
                {
                    Ok(timeline) => {
                        init.init(id, Data(Some(timeline)));
                    }
                    Err(message) => {
                        // The object exists only to be named by the fatal error.
                        init.init(id, Data(None));
                        obj.post_error(manager::Error::InvalidTimeline, message);
                    }
                }
            }
            _ => {}
        }
    }
);
