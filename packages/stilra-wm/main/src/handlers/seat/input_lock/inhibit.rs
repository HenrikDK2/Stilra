//! `zwp_keyboard_shortcuts_inhibit_manager_v1`: while the surface with an inhibitor has
//! keyboard focus, every key goes to it and compositor shortcuts stay off.

use super::*;
use crate::user_data::Data;
use wayland_protocols::wp::keyboard_shortcuts_inhibit::zv1::server::{
    zwp_keyboard_shortcuts_inhibit_manager_v1 as manager,
    zwp_keyboard_shortcuts_inhibitor_v1 as inhibitor,
};

pub(super) fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ZwpKeyboardShortcutsInhibitManagerV1, _>(1, Data(()));
}

use wm_seat_model::input_lock::Inhibitor;

global!(manager::ZwpKeyboardShortcutsInhibitManagerV1);

requests!(
    manager::ZwpKeyboardShortcutsInhibitManagerV1,
    Data<()>,
    |state, manager, request, _data, init| {
        let manager::Request::InhibitShortcuts { id, surface, .. } = request else {
            return;
        };

        let taken = state
            .pointer
            .lock
            .inhibitors
            .iter()
            .any(|i| i.surface == surface && i.object.is_alive());

        if taken {
            manager.post_error(
                manager::Error::AlreadyInhibited,
                "surface already has a shortcut inhibitor",
            );
            return;
        }

        state.pointer.lock.inhibitors.push(Inhibitor {
            object: init.init(id, Data(())),
            surface,
            active: false,
        });
        state.input_lock_focus();
    }
);

requests!(
    inhibitor::ZwpKeyboardShortcutsInhibitorV1,
    Data<()>,
    |state, object, request, _data, _init| {
        if let inhibitor::Request::Destroy = request {
            state
                .pointer
                .lock
                .inhibitors
                .retain(|i| &i.object != object);
        }
    }
);
