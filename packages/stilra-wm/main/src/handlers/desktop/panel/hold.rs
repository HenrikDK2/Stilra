//! `notification_hold` for the notifications daemon: the one panel event it may see.
//!
//! The daemon binds `wm_panel_v1` like the panel but is never trusted with requests or the
//! other events. It hides its toasts while the session is locked or a share hides
//! notifications, the same state that hides its layer surfaces here.

use super::{WmPanelV1, wm_panel_v1};
use crate::state::State;
use wayland_server::Resource;

/// First protocol version with `notification_hold`.
const HOLD_VERSION: u32 = 7;

#[derive(Default)]
pub(super) struct Holders {
    objects: Vec<WmPanelV1>,
    /// Last value sent to every object.
    sent: bool,
}

impl State {
    /// Keeps `obj` when `client` is the launched notifications daemon.
    pub(super) fn bind_holder(&mut self, client: &wayland_server::Client, obj: WmPanelV1) {
        let daemon = client
            .get_data::<crate::capture::policy::Origin>()
            .is_some_and(|origin| {
                origin.is_notifications(self.session.programs.notifications_pid())
            });

        if daemon {
            self.add_holder(obj);
        }
    }

    fn add_holder(&mut self, obj: WmPanelV1) {
        if obj.version() >= HOLD_VERSION {
            obj.notification_hold(self.notification_hold().into());
            self.panel.holders.objects.push(obj);
        }
    }

    /// Sends the hold to the daemon when it changed.
    pub(super) fn flush_holders(&mut self) {
        let held = self.notification_hold();
        let holders = &mut self.panel.holders;
        holders.objects.retain(Resource::is_alive);

        if holders.sent != held {
            holders.sent = held;

            for obj in &holders.objects {
                obj.notification_hold(held.into());
            }
        }
    }
}

impl super::Panel {
    pub(super) fn forget_holder(&mut self, obj: &wm_panel_v1::WmPanelV1) {
        self.holders.objects.retain(|holder| holder != obj);
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
