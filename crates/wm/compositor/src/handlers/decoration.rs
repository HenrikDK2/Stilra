use super::*;
global!(zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);
requests!(
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    (),
    |_s, _obj, req, _ud, init| {
        if let zxdg_decoration_manager_v1::Request::GetToplevelDecoration { id, .. } = req {
            init.init(id, ())
                .configure(zxdg_toplevel_decoration_v1::Mode::ServerSide)
        }
    }
);
requests!(zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1);
