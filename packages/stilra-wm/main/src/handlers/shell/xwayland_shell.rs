use crate::handlers::*;
use crate::state::access::AccessState as _;
use crate::user_data::Data;
use wayland_protocols::xwayland::shell::v1::server::{
    xwayland_shell_v1 as shell, xwayland_surface_v1 as surface,
};

impl GlobalDispatch<shell::XwaylandShellV1, Data<()>> for State {
    fn can_view(client: Client, _: &Data<()>) -> bool {
        client.get_data::<crate::xwayland::Peer>().is_some()
    }

    fn bind(
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<shell::XwaylandShellV1>,
        _: &Data<()>,
        init: &mut DataInit<'_, State>,
    ) {
        init.init(new, Data(()));
    }
}
requests!(
    shell::XwaylandShellV1,
    Data<()>,
    |s, obj, req, _ud, init| {
        if let shell::Request::GetXwaylandSurface { id, surface } = req {
            let Some(target) = s.surface_mut(&surface) else {
                return;
            };

            if target.xwayland.role
                || target.xdg.is_some()
                || target.layer_shell.role.is_some()
                || target.sub.is_some()
            {
                obj.post_error(shell::Error::Role, "surface already has a role");
                return;
            }

            target.xwayland.role = true;
            init.init(id, Data(surface));
        }
    }
);
requests!(
    surface::XwaylandSurfaceV1,
    Data<wl_surface::WlSurface>,
    |s, obj, req, wl, _init| {
        if let surface::Request::SetSerial {
            serial_lo,
            serial_hi,
        } = req
            && let Some(target) = s.surface_mut(wl)
        {
            let serial = (u64::from(serial_hi) << 32) | u64::from(serial_lo);

            if serial == 0 {
                obj.post_error(surface::Error::InvalidSerial, "zero serial");
            } else if target.x.serial.is_some() || target.xwayland.pending_serial.is_some() {
                obj.post_error(surface::Error::AlreadyAssociated, "serial already set");
            } else {
                target.xwayland.pending_serial = Some(serial);
            }
        }
    }
);
pub fn register(display: &DisplayHandle) {
    display.create_global::<State, shell::XwaylandShellV1, _>(1, Data(()));
}
