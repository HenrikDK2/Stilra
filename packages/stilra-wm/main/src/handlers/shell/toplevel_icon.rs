//! `xdg_toplevel_icon_v1`: per-toplevel icons, by theme name and/or pixels.
//!
//! Pixels are copied out of the client's shm buffers at `add_buffer`, so the
//! client may release them at once.

use crate::user_data::Data;
pub(crate) use wm_surface_model::icon::{IconDraft, ToplevelIcon, ToplevelIcons};
use wm_surface_model::icon::{MAX_CLIENT_ICON_BYTES, MAX_STORED_SIDE};

use crate::handlers::*;
use crate::trace::Event;
use crate::trace::protocol::ProtocolEvent;
use std::sync::{Arc, Mutex, atomic::Ordering};
use wayland_protocols::xdg::toplevel_icon::v1::server::{
    xdg_toplevel_icon_manager_v1 as manager, xdg_toplevel_icon_v1 as icon,
};
use wm_buffer::shm::Buffer;

/// Icon sizes advertised to clients: the panel draws 32 px icons at scale 1 and 2.
const PREFERRED_SIZES: [i32; 2] = [32, 64];

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::XdgToplevelIconManagerV1, _>(1, Data(()));
}

global!(manager::XdgToplevelIconManagerV1, |_state, object| {
    for size in PREFERRED_SIZES {
        object.icon_size(size);
    }

    object.done();
});

requests!(
    manager::XdgToplevelIconManagerV1,
    Data<()>,
    |state, _object, req, _data, init| {
        match req {
            manager::Request::CreateIcon { id } => {
                init.init(id, Data(Mutex::new(IconDraft::default())));
            }
            manager::Request::SetIcon { toplevel, icon } => {
                let Some(icon) = icon else {
                    state.set_toplevel_icon(&toplevel, None);
                    return;
                };
                let Some(mut draft) = icon
                    .data::<Data<Mutex<IconDraft>>>()
                    .and_then(|d| d.lock().ok())
                else {
                    return;
                };
                draft.used = true;

                // An unsupported-only update keeps the current icon. An explicitly
                // empty icon resets it, just like a null request.
                let empty = draft.icon.name.is_none() && draft.icon.images.is_empty();
                if empty && draft.skipped_image {
                    return;
                }

                let chosen = (!empty).then(|| draft.icon.clone());

                state.set_toplevel_icon(&toplevel, chosen);
            }
            _ => {}
        }
    }
);

impl Dispatch<icon::XdgToplevelIconV1, Data<Mutex<IconDraft>>> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        object: &icon::XdgToplevelIconV1,
        req: icon::Request,
        data: &Data<Mutex<IconDraft>>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        let Ok(mut guard) = data.lock() else {
            return;
        };
        let draft = &mut *guard;

        let changes = matches!(
            req,
            icon::Request::SetName { .. } | icon::Request::AddBuffer { .. }
        );

        if changes && draft.used {
            object.post_error(icon::Error::Immutable, "icon already in use");
            return;
        }

        // Unused drafts have no other owner, so the icon is still exclusive here.
        let Some(icon) = Arc::get_mut(&mut draft.icon) else {
            return;
        };

        match req {
            icon::Request::SetName { icon_name } => {
                icon.name = Some(wm_core::text::clamp(&icon_name).to_owned());
            }
            icon::Request::AddBuffer { buffer, scale } => {
                let Some(shm) = buffer.data::<Buffer>().filter(|shm| shm.w == shm.h) else {
                    object.post_error(icon::Error::InvalidBuffer, "need a square shm buffer");
                    return;
                };

                let budget = icon
                    .budget
                    .get_or_insert_with(|| state.shell.icons.client_budget(client.id()))
                    .clone();
                let current = budget.load(Ordering::Relaxed);
                let fits = usize::try_from(shm.w.min(MAX_STORED_SIDE))
                    .ok()
                    .and_then(|side| side.checked_mul(side)?.checked_mul(4))
                    .and_then(|need| current.checked_add(need))
                    .is_some_and(|total| total <= MAX_CLIENT_ICON_BYTES);

                // Only the backing and shape are protocol requirements. Resource
                // limits, unsupported formats and failed reads skip one variant.
                match fits
                    .then(|| wm_surface_model::icon::read(shm, scale, &mut draft.copy_attempts))
                    .flatten()
                {
                    Some(image) => {
                        let used = image.pixels.len() * 4;
                        budget.fetch_add(used, Ordering::Relaxed);
                        icon.charged_bytes += used;
                        icon.add(image);
                    }
                    None => draft.skipped_image = true,
                }
            }
            _ => {}
        }
    }
}

impl State {
    fn set_toplevel_icon(
        &mut self,
        toplevel: &xdg_toplevel::XdgToplevel,
        icon: Option<Arc<ToplevelIcon>>,
    ) {
        let surfaces = &self.surfaces;
        let Some(id) = surfaces
            .iter()
            .find(|s| s.window.toplevel.as_ref() == Some(toplevel))
            .map(|s| s.id)
        else {
            return;
        };

        self.shell.icons.remove(id);

        let event = ProtocolEvent::ToplevelIcon {
            surface: id,
            name: icon.as_ref().and_then(|icon| icon.name.clone()),
            sizes: icon
                .as_ref()
                .map(|icon| icon.images.iter().map(|image| image.size).collect())
                .unwrap_or_default(),
        };

        if let Some(icon) = icon {
            self.shell.icons.icons.push((id, icon));
        }

        self.trace.push(Event::Protocol(event));
        self.shell.foreign.changed();
        self.panel.icons_dirty = true;
    }
}
