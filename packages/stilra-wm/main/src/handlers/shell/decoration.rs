//! `zxdg_decoration_manager_v1`: wm always draws the borders, so every
//! toplevel is told `server_side` and every mode request is answered with it.
use super::toplevel::{OfToplevel, Toplevel};
use crate::handlers::*;
use crate::user_data::Data;
use std::sync::atomic::Ordering::Relaxed;

global!(zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);

requests!(
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    Data<()>,
    |_s, manager, req, _ud, init| {
        let zxdg_decoration_manager_v1::Request::GetToplevelDecoration { id, toplevel } = req
        else {
            return;
        };
        let decoration = init.init(id, Data(OfToplevel(toplevel.clone())));

        let already = toplevel
            .data::<Toplevel>()
            .is_none_or(|role| role.decorated.swap(true, Relaxed));

        if already {
            manager.post_error(
                zxdg_toplevel_decoration_v1::Error::AlreadyConstructed,
                "toplevel already has a decoration object",
            );
            return;
        }

        decoration.configure(zxdg_toplevel_decoration_v1::Mode::ServerSide);
    }
);

requests!(
    zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
    Data<OfToplevel>,
    |_s, decoration, req, toplevel, _init| {
        match req {
            zxdg_toplevel_decoration_v1::Request::SetMode { .. }
            | zxdg_toplevel_decoration_v1::Request::UnsetMode => {
                decoration.configure(zxdg_toplevel_decoration_v1::Mode::ServerSide);
            }
            zxdg_toplevel_decoration_v1::Request::Destroy => {
                if let Some(role) = toplevel.data::<Toplevel>() {
                    role.decorated.store(false, Relaxed);
                }
            }
            _ => {}
        }
    }
);
