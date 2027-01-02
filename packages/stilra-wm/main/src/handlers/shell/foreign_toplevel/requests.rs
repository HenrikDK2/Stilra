use super::events::listed;
use crate::drag::DragState as _;
use crate::drag::float::DragFloatState as _;
use crate::input::focus::FocusStateApi as _;
use crate::render::animation::indicator::AnimationIndicatorState as _;
use crate::state::State;
use crate::user_data::Data;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::window::WindowState as _;
use wayland_protocols::ext::foreign_toplevel_list::v1::server::{
    ext_foreign_toplevel_handle_v1 as ext_handle, ext_foreign_toplevel_list_v1 as ext_list,
};
use wayland_protocols_wlr::foreign_toplevel::v1::server::{
    zwlr_foreign_toplevel_handle_v1 as wlr_handle, zwlr_foreign_toplevel_manager_v1 as wlr_list,
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle};
use wm_shell_model::foreign_toplevel::{ExtHandle, Manager, WlrHandle};

macro_rules! invalidate_on_destroy {
    ($interface:ty, $data:ty) => {
        fn destroyed(
            state: &mut Self,
            _: wayland_server::backend::ClientId,
            _: &$interface,
            _: &$data,
        ) {
            state.shell.foreign.changed();
        }
    };
}

macro_rules! manager_requests {
    ($module:ident::$interface:ident, $variant:ident) => {
        impl Dispatch<$module::$interface, Data<()>> for State {
            fn request(
                state: &mut Self,
                _: &Client,
                list: &$module::$interface,
                request: $module::Request,
                _: &Data<()>,
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
                if matches!(request, $module::Request::Stop)
                    && let Some(sub) = state.shell.foreign.subscriptions.iter_mut().find(|sub| {
                        matches!(&sub.manager, Manager::$variant(manager) if manager == list)
                    })
                    && !sub.stopped
                {
                    sub.stopped = true;
                    list.finished();
                    state.shell.foreign.changed();
                }
            }

            invalidate_on_destroy!($module::$interface, Data<()>);
        }
    };
}

manager_requests!(ext_list::ExtForeignToplevelListV1, Ext);
manager_requests!(wlr_list::ZwlrForeignToplevelManagerV1, Wlr);

impl Dispatch<ExtHandle, Data<(u32, u64)>> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtHandle,
        _: ext_handle::Request,
        _: &Data<(u32, u64)>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
    invalidate_on_destroy!(ExtHandle, Data<(u32, u64)>);
}

impl Dispatch<WlrHandle, Data<(u32, u64)>> for State {
    fn request(
        state: &mut Self,
        client: &Client,
        _: &WlrHandle,
        req: wlr_handle::Request,
        key: &Data<(u32, u64)>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use wlr_handle::Request::*;

        // Seeing a window is not control over it: only the panel (or an app with
        // `panel-control = allow`) may activate, minimize, resize or close windows.
        if !crate::handlers::desktop::trust::is_trusted_panel(state, client) {
            return;
        }

        if state.session.lock.locked() {
            return;
        }

        let Some(surface) = state
            .surfaces
            .iter()
            .find(|surface| (surface.id, surface.map_generation) == key.0 && listed(surface))
        else {
            return;
        };
        let id = surface.id;

        match req {
            SetMinimized | UnsetMinimized => {
                state.focus_by_pointer();
                state.set_minimized(id, matches!(req, SetMinimized));
                state.focus_by_other();
            }
            Activate { .. } => {
                state.panel_activate(id);
            }
            Close => {
                if let Some(xid) = surface.x.window {
                    state.x.close.push(xid);
                } else if let Some(role) = &surface.window.toplevel {
                    role.close();
                }
            }
            SetFullscreen { .. } | UnsetFullscreen => {
                let fullscreen = matches!(req, SetFullscreen { .. });
                state.model.set_fullscreen(id, fullscreen);

                if fullscreen && state.model.rect(id).is_some() && state.model.current() != Some(id)
                {
                    state.model.focus(id);
                }

                state.arrange();
            }
            SetMaximized | UnsetMaximized => {
                state.set_floating(id, matches!(req, UnsetMaximized), None)
            }
            _ => {}
        }
    }
    invalidate_on_destroy!(WlrHandle, Data<(u32, u64)>);
}

pub(crate) trait ForeignRequestState {
    /// Only panel selections count as input, not ordinary activation requests.
    fn panel_activate(&mut self, id: u32);

    /// Show and focus toplevel `id`, switching to its workspace.
    fn activate_toplevel(&mut self, id: u32);
}

impl ForeignRequestState for State {
    fn panel_activate(&mut self, id: u32) {
        self.focus_by_pointer();
        self.activate_toplevel(id);
        self.focus_by_other();
    }

    fn activate_toplevel(&mut self, id: u32) {
        if self.session.lock.locked() {
            return;
        }

        let Some(surface) = self.surfaces.iter().find(|surface| surface.id == id) else {
            return;
        };

        let owner = if surface.x.floating {
            surface.window.parent_id.unwrap_or(id)
        } else {
            id
        };

        let visible_tile = surface.window.toplevel.is_some()
            && surface.decoration.tiled_outline
            && surface.rect.is_some()
            && surface.visual.is_none();

        self.restore_minimized(id);

        if owner != id {
            self.restore_minimized(owner);
        }

        if let Some(space) = self.model.workspace_of(owner) {
            self.demand_focus = None;
            let same_workspace = self.model.active_workspace() == space;
            self.switch_workspace(space);
            self.model.focus(owner);

            // Focusing a visible tile leaves its content and stacking intact.
            // Arrange tracks marks and geometry, and clients damage their own decorations.
            if !(same_workspace && visible_tile)
                && let Some(rect) = self.model.rect(owner)
            {
                self.dirty.add(rect);
            }

            self.arrange();
        } else if owner == id {
            self.demand_focus = None;
            self.arrange();
        }

        if self
            .surfaces
            .iter()
            .any(|w| w.id == id && w.x.floating && w.rect.is_some())
        {
            self.change_focus(Some(id));
        }
    }
}
