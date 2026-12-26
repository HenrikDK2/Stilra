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
    entries: Vec<Entry>,
}

struct Entry {
    object: Handle,
    pending: String,
    published: Option<String>,
}

/// Client state that keeps the toplevel listing; [`listing!`] adds its dispatch.
pub(super) trait Listing {
    fn toplevels(&mut self) -> &mut Toplevels;
}

impl Toplevels {
    pub(super) fn add(&mut self, toplevel: handle::ExtForeignToplevelHandleV1) {
        self.entries.push(Entry {
            object: toplevel,
            pending: String::new(),
            published: None,
        });
    }

    pub(super) fn update(&mut self, toplevel: &Handle, event: handle::Event) {
        let Some(index) = self
            .entries
            .iter()
            .position(|item| &item.object == toplevel)
        else {
            return;
        };

        let entry = &mut self.entries[index];

        match event {
            handle::Event::AppId { app_id } => entry.pending = app_id,
            handle::Event::Done => entry.published = Some(entry.pending.clone()),
            handle::Event::Closed => self.entries.remove(index).object.destroy(),
            _ => {}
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
            .find(|item| item.published.as_deref() == Some(app_id.as_str()))
            .map(|item| item.object.clone());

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
                window::Listing::toplevels(state).update(toplevel,event);
            }
        }

        delegate_noop!($state: ignore window::ToplevelSources);
    };
}

pub(super) use listing;

#[test]
fn app_ids_publish_on_done_and_closed_handles_retire() {
    use wayland_client::Proxy;
    struct Registry;
    delegate_noop!(Registry: ignore wl_registry::WlRegistry);
    delegate_noop!(Registry: ignore Handle);

    let (client, _server) = std::os::unix::net::UnixStream::pair().unwrap();
    let conn = Connection::from_socket(client).unwrap();
    let queue = conn.new_event_queue::<Registry>();
    let handle = &queue.handle();
    let registry = conn.display().get_registry(handle, ());
    let first: Handle = registry.bind(1, 1, handle, ());
    let second: Handle = registry.bind(2, 1, handle, ());
    let mut listing = Toplevels::default();
    listing.add(first.clone());
    listing.add(second.clone());

    let app = |id: &str| handle::Event::AppId { app_id: id.into() };
    listing.update(&first, app("alpha"));
    listing.update(&second, handle::Event::Done);
    assert_eq!(listing.entries[0].published, None);
    assert_eq!(listing.entries[1].published.as_deref(), Some(""));
    listing.update(&first, handle::Event::Done);
    listing.update(&first, app("beta"));
    assert_eq!(listing.entries[0].published.as_deref(), Some("alpha"));
    listing.update(&first, handle::Event::Done);
    assert_eq!(listing.entries[0].published.as_deref(), Some("beta"));

    listing.update(&first, handle::Event::Closed);
    assert!(!first.is_alive());
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].object, second);
    assert!(second.is_alive());
}
