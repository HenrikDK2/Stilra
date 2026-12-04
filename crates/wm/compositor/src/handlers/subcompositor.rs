use super::*;
global!(wl_subcompositor::WlSubcompositor);
requests!(
    wl_subcompositor::WlSubcompositor,
    (),
    |_s, _obj, req, _ud, init| {
        if let wl_subcompositor::Request::GetSubsurface { id, .. } = req {
            init.init(id, ());
        }
    }
);
requests!(wl_subsurface::WlSubsurface);
