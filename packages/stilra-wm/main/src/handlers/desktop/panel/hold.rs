//! `notification_hold` and `focused_output` for the notifications daemon: the panel events
//! it may see.
//!
//! The daemon binds `wm_panel_v1` like the panel but is never trusted with requests or the
//! other events. It hides its toasts while the session is locked or a share hides
//! notifications, the same state that hides its layer surfaces here.

use super::{WmPanelV1, wm_panel_v1};
use crate::state::State;
use wayland_server::Resource;

/// First protocol version with `notification_hold`.
const HOLD_VERSION: u32 = 7;
/// First protocol version with `focused_output`.
const FOCUS_VERSION: u32 = 14;

#[derive(Default)]
pub(super) struct Holders {
    objects: Vec<WmPanelV1>,
    /// Last value sent to every object.
    sent: bool,
    /// Id of the focused output sent last.
    focused: u32,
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

            self.send_focused_output(&obj);
            self.panel.holders.objects.push(obj);
        }
    }

    pub(super) fn send_focused_output(&self, obj: &WmPanelV1) {
        if obj.version() >= FOCUS_VERSION
            && let Some(output) = self.outputs.get(self.model.focused_monitor())
        {
            obj.focused_output(output.name.clone());
        }
    }

    /// Whether the currently focused output has not yet been announced to panel/holders.
    pub(crate) fn focused_output_unannounced(&self) -> bool {
        self.outputs
            .get(self.model.focused_monitor())
            .is_some_and(|output| self.panel.holders.focused != output.id)
    }

    /// Tells the daemon which output its next toasts belong on, and the panel.
    pub(crate) fn announce_focused_output(&mut self) {
        let Some(output) = self.outputs.get(self.model.focused_monitor()) else {
            return;
        };
        let holders = &mut self.panel.holders;

        if holders.focused == output.id {
            return;
        }

        holders.focused = output.id;
        let mut sent = false;

        for obj in holders.objects.iter().chain(&self.panel.clients) {
            if obj.version() >= FOCUS_VERSION && obj.is_alive() {
                obj.focused_output(output.name.clone());
                sent = true;
            }
        }

        if sent {
            self.pointer.motion.note_client_event();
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
