//! `zwp_idle_inhibit_manager_v1`: a surface keeps the session awake while it is visible.

use crate::handlers::*;
use crate::session::idle::Inhibitor;
use wayland_protocols::wp::idle_inhibit::zv1::server::{
    zwp_idle_inhibit_manager_v1 as manager, zwp_idle_inhibitor_v1 as inhibitor,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpIdleInhibitManagerV1, _>(1, ());
}

global!(manager::ZwpIdleInhibitManagerV1);

requests!(
    manager::ZwpIdleInhibitManagerV1,
    (),
    |state, _manager, request, _data, init| {
        if let manager::Request::CreateInhibitor { id, surface } = request {
            state.idle.inhibitors.push(Inhibitor {
                object: init.init(id, ()),
                surface,
            });
        }
    }
);

requests!(inhibitor::ZwpIdleInhibitorV1);
