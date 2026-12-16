//! Toplevel capture sources for the capture clients: `capture-window OUT APP_ID`
//! (and `cursor-session OUT APP_ID`) pick the toplevel listed by
//! `ext_foreign_toplevel_list_v1` with that app id (an empty id matches the
//! first toplevel without one).
//!
//! The listing's dispatch comes from [`listing!`], so any client state can use it.
use super::*;
use wayland_protocols::ext::image_capture_source::v1::client as capture_source;

pub(super) use capture_source::ext_foreign_toplevel_image_capture_source_manager_v1 as sources;
pub(super) use handle::ExtForeignToplevelHandleV1 as Handle;
pub(super) use sources::ExtForeignToplevelImageCaptureSourceManagerV1 as ToplevelSources;
pub(super) use wayland_protocols::ext::foreign_toplevel_list::v1::client::{
    ext_foreign_toplevel_handle_v1 as handle, ext_foreign_toplevel_list_v1 as list,
};

use capture_source::ext_image_capture_source_v1 as source;

/// Listed toplevels with their app ids.
#[derive(Default)]
pub(super) struct Toplevels {
    entries: Vec<(handle::ExtForeignToplevelHandleV1, String)>,
}

/// Client state that keeps the toplevel listing; [`listing!`] adds its dispatch.
pub(super) trait Listing {
    fn toplevels(&mut self) -> &mut Toplevels;
}

impl Toplevels {
    pub(super) fn add(&mut self, toplevel: handle::ExtForeignToplevelHandleV1) {
        self.entries.push((toplevel, String::new()));
    }

    pub(super) fn name(&mut self, toplevel: &handle::ExtForeignToplevelHandleV1, app_id: String) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|(listed, _)| listed == toplevel)
        {
            entry.1 = app_id;
        }
    }
}

/// Wait until the toplevel with `app_id` is listed, then create its capture source.
pub(super) fn source<S>(
    globals: &wayland_client::globals::GlobalList,
    queue: &mut wayland_client::EventQueue<S>,
    state: &mut S,
) -> Result<source::ExtImageCaptureSourceV1, Box<dyn std::error::Error>>
where
    S: Listing
        + Dispatch<list::ExtForeignToplevelListV1, ()>
        + Dispatch<ToplevelSources, ()>
        + Dispatch<source::ExtImageCaptureSourceV1, ()>
        + 'static,
{
    let app_id = std::env::args().nth(3).ok_or("missing app id")?;
    let handle = &queue.handle();
    let _list: list::ExtForeignToplevelListV1 = globals.bind(handle, 1..=1, ())?;
    let sources: ToplevelSources = globals.bind(handle, 1..=1, ())?;

    loop {
        let listed = state
            .toplevels()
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

/// Dispatch of the toplevel listing for client state `$state`.
macro_rules! listing {
    ($state:ident) => {
        impl Dispatch<window::list::ExtForeignToplevelListV1, ()> for $state {
            fn event(
                state: &mut Self,
                _: &window::list::ExtForeignToplevelListV1,
                event: window::list::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let window::list::Event::Toplevel { toplevel } = event {
                    window::Listing::toplevels(state).add(toplevel);
                }
            }

            wayland_client::event_created_child!($state, window::list::ExtForeignToplevelListV1, [
                window::list::EVT_TOPLEVEL_OPCODE => (window::Handle, ())
            ]);
        }

        impl Dispatch<window::handle::ExtForeignToplevelHandleV1, ()> for $state {
            fn event(
                state: &mut Self,
                toplevel: &window::handle::ExtForeignToplevelHandleV1,
                event: window::handle::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
                if let window::handle::Event::AppId { app_id } = event {
                    window::Listing::toplevels(state).name(toplevel, app_id);
                }
            }
        }

        delegate_noop!($state: ignore window::ToplevelSources);
    };
}

pub(super) use listing;
