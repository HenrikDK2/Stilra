//! `ext_idle_notifier_v1`: clients learn when the user has been idle for a timeout. Version 2
//! adds input-only idle notifications that ignore inhibitors.

use crate::handlers::*;
use crate::session::idle::Watch;
use wayland_protocols::ext::idle_notify::v1::server::{
    ext_idle_notification_v1 as notification, ext_idle_notifier_v1 as notifier,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, notifier::ExtIdleNotifierV1, _>(2, ());
}

global!(notifier::ExtIdleNotifierV1);

requests!(
    notifier::ExtIdleNotifierV1,
    (),
    |state, _notifier, request, _data, init| {
        let (id, timeout, respects_inhibitors) = match request {
            notifier::Request::GetIdleNotification { id, timeout, .. } => (id, timeout, true),
            notifier::Request::GetInputIdleNotification { id, timeout, .. } => (id, timeout, false),
            _ => return,
        };

        let timeout_ns = state.idle.watch_timeout_ns(timeout);
        let now = stilra_sys::time::monotonic_ns();

        state.idle.watches.push(Watch {
            object: init.init(id, ()),
            timeout_ms: timeout,
            timeout_ns,
            created_ns: now,
            respects_inhibitors,
            idled: false,
        });
        state.idle_evaluate(now);
    }
);

requests!(notification::ExtIdleNotificationV1);
