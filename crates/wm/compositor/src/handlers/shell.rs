use super::*;
global!(xdg_wm_base::XdgWmBase);
requests!(xdg_wm_base::XdgWmBase, (), |_s, _obj, req, _ud, init| {
    match req {
        xdg_wm_base::Request::GetXdgSurface { id, surface } => {
            let role = init.init(id, surface.clone());
            _s.surface_mut(&surface).xdg = Some(role);
        }
        xdg_wm_base::Request::CreatePositioner { id } => {
            init.init(id, ());
        }
        _ => {}
    }
});
requests!(xdg_positioner::XdgPositioner);
requests!(
    xdg_surface::XdgSurface,
    wl_surface::WlSurface,
    |s, _obj, req, surface, init| {
        match req {
            xdg_surface::Request::GetToplevel { id } => {
                let top = init.init(id, ());
                s.prepare(surface);
                s.surface_mut(surface).top = Some(top);
            }
            xdg_surface::Request::GetPopup { id, .. } => {
                init.init(id, ()).popup_done();
            }
            _ => {}
        }
    }
);
requests!(xdg_popup::XdgPopup);
requests!(xdg_toplevel::XdgToplevel);
