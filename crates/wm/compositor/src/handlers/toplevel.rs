use super::shell::Positioner;
use super::*;
use std::sync::Mutex;
global!(xdg_wm_base::XdgWmBase);
requests!(xdg_wm_base::XdgWmBase, (), |_s, _obj, req, _ud, init| {
    match req {
        xdg_wm_base::Request::GetXdgSurface { id, surface } => {
            let role = init.init(id, surface.clone());
            if let Some(surf) = _s.surface_mut(&surface) {
                surf.xdg = Some(role);
            } else {
                role.post_error(0u32, "missing surface")
            }
        }
        xdg_wm_base::Request::CreatePositioner { id } => {
            init.init(id, Mutex::new(Positioner::default()));
        }
        _ => {}
    }
});
requests!(
    xdg_toplevel::XdgToplevel,
    wl_surface::WlSurface,
    |s, _obj, req, surface, _init| {
        let Some(top) = s
            .surfaces
            .iter_mut()
            .find(|w| w.obj == *surface && w.top.as_ref() == Some(_obj))
        else {
            return;
        };
        match req {
            xdg_toplevel::Request::SetAppId { app_id } => {
                top.pass_combos.clear();
                top.pass_combos.extend(
                    s.keys
                        .pass
                        .iter()
                        .filter(|r| r.matches(&app_id))
                        .map(|r| r.combo),
                );
                top.pass_combos.sort_unstable();
                top.pass_combos.dedup();
                top.settings = s.window.resolve(&s.apps, Some(&app_id));
                top.app_id = Some(app_id);
                if top.mapped {
                    s.resolve_effects();
                }
            }
            xdg_toplevel::Request::SetParent { parent } => {
                let id = top.id;
                let parent = parent.and_then(|p| {
                    s.surfaces
                        .iter()
                        .find(|w| w.top.as_ref() == Some(&p))
                        .map(|w| w.id)
                });
                s.surface_mut(surface).unwrap().parent_id = parent;
                if parent.is_some() {
                    s.set_floating(id, true, None);
                }
            }
            xdg_toplevel::Request::SetMinSize { width, height } => {
                top.pending_limits.min = (width, height)
            }
            xdg_toplevel::Request::SetMaxSize { width, height } => {
                top.pending_limits.max = (width, height)
            }
            xdg_toplevel::Request::SetMaximized => {
                top.initial_float = Some(false);
                let id = top.id;
                s.set_floating(id, false, None);
            }
            xdg_toplevel::Request::UnsetMaximized => {
                top.initial_float = Some(true);
                let id = top.id;
                s.set_floating(id, true, None);
            }
            xdg_toplevel::Request::Move { serial, .. }
            | xdg_toplevel::Request::Resize { serial, .. } => {
                let id = top.id;
                if let Some((owner, button, press)) = s.pressed_button
                    && owner == id
                    && press == serial
                {
                    s.start_interactive(
                        id,
                        button,
                        matches!(req, xdg_toplevel::Request::Resize { .. }),
                        false,
                    );
                }
            }
            xdg_toplevel::Request::SetTitle { title } => top.title = title,
            _ => {}
        }
    }
);
