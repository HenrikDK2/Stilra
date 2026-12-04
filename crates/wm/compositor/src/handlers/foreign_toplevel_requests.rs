use super::*;

macro_rules! invalidate_on_destroy {
    ($interface:ty, $data:ty) => {
        fn destroyed(
            state: &mut Self,
            _: wayland_server::backend::ClientId,
            _: &$interface,
            _: &$data,
        ) {
            state.foreign.changed();
        }
    };
}

macro_rules! manager_requests {
    ($module:ident::$interface:ident, $variant:ident) => {
        impl Dispatch<$module::$interface, ()> for State {
            fn request(
                state: &mut Self,
                _: &Client,
                list: &$module::$interface,
                request: $module::Request,
                _: &(),
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
                if matches!(request, $module::Request::Stop)
                    && let Some(sub) = state.foreign.subscriptions.iter_mut().find(|sub| {
                        matches!(&sub.manager, Manager::$variant(manager) if manager == list)
                    })
                    && !sub.stopped
                {
                    sub.stopped = true;
                    list.finished();
                    state.foreign.changed();
                }
            }

            invalidate_on_destroy!($module::$interface, ());
        }
    };
}

manager_requests!(ext_list::ExtForeignToplevelListV1, Ext);
manager_requests!(wlr_list::ZwlrForeignToplevelManagerV1, Wlr);

impl Dispatch<ExtHandle, Key> for State {
    fn request(
        _: &mut Self,
        _: &Client,
        _: &ExtHandle,
        _: ext_handle::Request,
        _: &Key,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
    }
    invalidate_on_destroy!(ExtHandle, Key);
}

impl Dispatch<WlrHandle, Key> for State {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &WlrHandle,
        req: wlr_handle::Request,
        key: &Key,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        use wlr_handle::Request::*;
        let Some(surface) = s
            .surfaces
            .iter()
            .find(|surface| (surface.id, surface.map_generation) == *key && listed(surface))
        else {
            return;
        };
        let id = surface.id;
        match req {
            Activate { .. } => {
                let owner = if surface.xfloating {
                    surface.parent_id.unwrap_or(id)
                } else {
                    id
                };
                if let Some(space) = s.model.workspace_of(owner) {
                    s.model.switch(space);
                    s.model.focus(owner);
                    if let Some(rect) = s.model.rect(owner) {
                        s.dirty.add(rect);
                    }
                    s.arrange();
                }
                if s.surfaces
                    .iter()
                    .any(|w| w.id == id && w.xfloating && w.rect.is_some())
                {
                    s.change_focus(Some(id));
                }
            }
            Close => {
                if let Some(xid) = surface.xwindow {
                    s.xclose.push(xid);
                } else if let Some(role) = &surface.top {
                    role.close();
                }
            }
            SetFullscreen { .. } | UnsetFullscreen => {
                let fullscreen = matches!(req, SetFullscreen { .. });
                s.model.set_fullscreen(id, fullscreen);
                if fullscreen && s.model.rect(id).is_some() && s.model.current() != Some(id) {
                    s.model.focus(id);
                }
                s.arrange();
            }
            SetMaximized | UnsetMaximized => {
                s.set_floating(id, matches!(req, UnsetMaximized), None)
            }
            _ => {}
        }
    }
    invalidate_on_destroy!(WlrHandle, Key);
}
