use crate::user_data::Data;
use wayland_protocols::wp::tearing_control::v1::server::{
    wp_tearing_control_manager_v1 as manager, wp_tearing_control_v1 as control,
};
use wayland_server::protocol::wl_surface;
use wayland_server::{DisplayHandle, Resource, WEnum};
use wm_state::State;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpTearingControlManagerV1, _>(1, Data(()));
}

global!(manager::WpTearingControlManagerV1);

surface_extension!(
    manager::WpTearingControlManagerV1,
    GetTearingControl,
    |surface| !std::mem::replace(&mut surface.hints.tearing.active, true),
    manager::Error::TearingControlExists,
    "duplicate tearing control",
);

requests!(
    control::WpTearingControlV1,
    Data<wl_surface::WlSurface>,
    |state, _object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            return;
        };

        match req {
            control::Request::SetPresentationHint {
                hint: WEnum::Value(hint),
            } => {
                surface.hints.tearing.pending = Some(hint == control::PresentationHint::Async);
            }
            control::Request::Destroy => {
                surface.hints.tearing.active = false;
                surface.hints.tearing.pending = Some(false);
            }
            _ => {}
        }
    }
);
