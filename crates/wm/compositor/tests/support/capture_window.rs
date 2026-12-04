//! Toplevel capture sources for the capture client: `capture-window OUT APP_ID`
//! picks the toplevel listed by `ext_foreign_toplevel_list_v1` with that app id
//! (an empty id matches the first toplevel without one).
use super::*;
use wayland_client::event_created_child;
use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1 as handle, ext_foreign_toplevel_list_v1 as list,
};

use capture_source::ext_foreign_toplevel_image_capture_source_manager_v1 as toplevel_sources;
use wayland_protocols::ext::image_capture_source::v1::client as capture_source;

/// Listed toplevels with their app ids.
#[derive(Default)]
pub(super) struct Toplevels {
    entries: Vec<(handle::ExtForeignToplevelHandleV1, String)>,
}

/// Wait until the toplevel with `app_id` is listed, then create its capture source.
pub(super) fn source(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<Capture>,
    state: &mut Capture,
) -> Result<source::ExtImageCaptureSourceV1, Box<dyn std::error::Error>> {
    let app_id = std::env::args().nth(3).ok_or("missing app id")?;
    let handle = &queue.handle();
    let _list: list::ExtForeignToplevelListV1 = globals.bind(handle, 1..=1, ())?;
    let sources: toplevel_sources::ExtForeignToplevelImageCaptureSourceManagerV1 =
        globals.bind(handle, 1..=1, ())?;

    loop {
        let listed = state
            .toplevels
            .entries
            .iter()
            .find(|(_, id)| *id == app_id)
            .map(|(toplevel, _)| toplevel.clone());

        if let Some(toplevel) = listed {
            return Ok(sources.create_source(&toplevel, handle, ()));
        }

        queue.blocking_dispatch(state)?;
    }
}

impl Dispatch<list::ExtForeignToplevelListV1, ()> for Capture {
    fn event(
        state: &mut Self,
        _: &list::ExtForeignToplevelListV1,
        event: list::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let list::Event::Toplevel { toplevel } = event {
            state.toplevels.entries.push((toplevel, String::new()));
        }
    }

    event_created_child!(Capture, list::ExtForeignToplevelListV1, [
        list::EVT_TOPLEVEL_OPCODE => (handle::ExtForeignToplevelHandleV1, ())
    ]);
}

impl Dispatch<handle::ExtForeignToplevelHandleV1, ()> for Capture {
    fn event(
        state: &mut Self,
        toplevel: &handle::ExtForeignToplevelHandleV1,
        event: handle::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let handle::Event::AppId { app_id } = event else {
            return;
        };

        if let Some(entry) = state
            .toplevels
            .entries
            .iter_mut()
            .find(|(listed, _)| listed == toplevel)
        {
            entry.1 = app_id;
        }
    }
}

delegate_noop!(Capture: ignore toplevel_sources::ExtForeignToplevelImageCaptureSourceManagerV1);
