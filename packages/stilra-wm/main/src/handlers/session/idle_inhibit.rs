//! `zwp_idle_inhibit_manager_v1`: a surface keeps the session awake while it is visible.

use crate::handlers::*;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::user_data::Data;
use wayland_protocols::wp::idle_inhibit::zv1::server::{
    zwp_idle_inhibit_manager_v1 as manager, zwp_idle_inhibitor_v1 as inhibitor,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpIdleInhibitManagerV1, _>(1, Data(()));
}

global!(manager::ZwpIdleInhibitManagerV1);

requests!(
    manager::ZwpIdleInhibitManagerV1,
    Data<()>,
    |state, _manager, request, _data, init| {
        if let manager::Request::CreateInhibitor { id, surface } = request {
            state.session.idle.inhibit(init.init(id, Data(())), surface);
        }
    }
);

tracked_requests!(inhibitor::ZwpIdleInhibitorV1);
