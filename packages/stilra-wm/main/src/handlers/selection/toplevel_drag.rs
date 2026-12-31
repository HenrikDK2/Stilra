use crate::handlers::user_data::Data;
use crate::handlers::*;
use crate::state::Surface;
use wayland_protocols::xdg::toplevel_drag::v1::server::{
    xdg_toplevel_drag_manager_v1 as manager, xdg_toplevel_drag_v1 as drag,
};

use wl_data_source::WlDataSource;

pub(in crate::handlers) fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::XdgToplevelDragManagerV1, _>(1, Data(()));
}

global!(manager::XdgToplevelDragManagerV1);

#[derive(Clone)]
pub(super) struct Attachment {
    pub(super) top: xdg_toplevel::XdgToplevel,
    pub(super) offset: (i32, i32),
    pub(super) generation: u64,
}

impl Attachment {
    /// Valid from attachment through the next map, and invalid after its unmap.
    fn generation(surface: &Surface) -> u64 {
        surface
            .map_generation
            .wrapping_sub(u64::from(surface.mapped))
    }

    pub(super) fn surface<'a>(&self, state: &'a State) -> Option<&'a Surface> {
        state.surfaces.iter().find(|surface| {
            surface.window.toplevel.as_ref() == Some(&self.top)
                && self.top.is_alive()
                && Self::generation(surface) == self.generation
        })
    }
}

#[derive(Default)]
pub(super) struct Extension {
    pub(super) requested: bool,
    pub(super) ended: bool,
    pub(super) attached: Option<Attachment>,
}

requests!(
    manager::XdgToplevelDragManagerV1,
    Data<()>,
    |_state, object, message, _data, init| {
        if let manager::Request::GetXdgToplevelDrag { id, data_source } = message {
            let mut source = super::dnd::source(&data_source).lock().unwrap();

            if source.extension.requested || source.used {
                object.post_error(manager::Error::InvalidSource, "data source already used");
            } else {
                source.extension.requested = true;
                init.init(id, Data(data_source.clone()));
            }
        }
    }
);

requests!(
    drag::XdgToplevelDragV1,
    Data<WlDataSource>,
    |state, object, message, data_source, _init| {
        if !data_source.is_alive() {
            return;
        }

        let mut source = super::dnd::source(data_source).lock().unwrap();
        let extension = &mut source.extension;

        match message {
            drag::Request::Destroy if !extension.ended => {
                object.post_error(drag::Error::OngoingDrag, "drag has not ended");
            }
            drag::Request::Attach {
                toplevel,
                x_offset,
                y_offset,
            } => {
                if extension
                    .attached
                    .as_ref()
                    .and_then(|attached| attached.surface(state))
                    .is_some()
                {
                    object.post_error(drag::Error::ToplevelAttached, "toplevel already attached");
                } else if let Some(surface) = state
                    .surfaces
                    .iter()
                    .find(|surface| surface.window.toplevel.as_ref() == Some(&toplevel))
                {
                    extension.attached = Some(Attachment {
                        top: toplevel,
                        offset: (x_offset, y_offset),
                        generation: Attachment::generation(surface),
                    });
                    drop(source);
                    state.update_dnd(0);
                }
            }
            _ => {}
        }
    }
);
