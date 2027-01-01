//! `ext_idle_notifier_v1`: clients learn when the user has been idle for a timeout. Version 2
//! adds input-only idle notifications that ignore inhibitors.

use crate::handlers::*;
use crate::session::idle::Watch;
use crate::session::idle::evaluate::IdleEvaluateState as _;
use crate::state::lifecycle::cleanup::LifecycleCleanupState as _;
use crate::user_data::Data;
use wayland_protocols::ext::idle_notify::v1::server::{
    ext_idle_notification_v1 as notification, ext_idle_notifier_v1 as notifier,
};

/// Most idle notifications one client may hold at once.
const MAX_WATCHES_PER_CLIENT: usize = 16;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, notifier::ExtIdleNotifierV1, _>(2, Data(()));
}

// Sandboxed clients must not observe session-wide input/idle timing.
restricted!(notifier::ExtIdleNotifierV1);

requests!(
    notifier::ExtIdleNotifierV1,
    Data<()>,
    |state, notifier, request, _data, init| {
        let (id, timeout, respects_inhibitors) = match request {
            notifier::Request::GetIdleNotification { id, timeout, .. } => (id, timeout, true),
            notifier::Request::GetInputIdleNotification { id, timeout, .. } => (id, timeout, false),
            _ => return,
        };

        let object = init.init(id, Data(()));
        state.session.idle.cleanup();

        let count = state
            .session
            .idle
            .watches
            .iter()
            .filter(|watch| watch.object.id().same_client_as(&object.id()))
            .count();
        if count >= MAX_WATCHES_PER_CLIENT {
            notifier.post_error(0u32, "too many idle notifications");
            return;
        }

        let timeout_ns = state.session.idle.watch_timeout_ns(timeout);
        let now = stilra_sys::time::monotonic_ns();

        state.session.idle.watches.push(Watch {
            object,
            timeout_ms: timeout,
            timeout_ns,
            created_ns: now,
            respects_inhibitors,
            idled: false,
        });
        state.idle_evaluate(now);
    }
);

tracked_requests!(notification::ExtIdleNotificationV1);
