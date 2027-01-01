//! `notification_hold` and `focused_output` for the notifications daemon: the panel events
//! it may see.
//!
//! The daemon binds `wm_panel_v1` like the panel but is never trusted with requests or the
//! other events. It hides its toasts while the session is locked or a share hides
//! notifications, the same state that hides its layer surfaces here.

use super::WmPanelV1;
use crate::handlers::desktop::panel::capture::PanelCaptureState as _;
use crate::state::State;
use wayland_server::Resource;

/// First protocol version with `notification_hold`.
const HOLD_VERSION: u32 = 7;
/// First protocol version with `focused_output`.
const FOCUS_VERSION: u32 = 14;

pub(crate) trait PanelHoldState {
    /// Keeps `obj` when `client` is the launched notifications daemon.
    fn bind_holder(&mut self, client: &wayland_server::Client, obj: WmPanelV1);

    fn send_focused_output(&self, obj: &WmPanelV1);

    /// Whether the currently focused output has not yet been announced to panel/holders.
    fn focused_output_unannounced(&self) -> bool;

    /// Tells the daemon which output its next toasts belong on, and the panel.
    fn announce_focused_output(&mut self);

    /// Sends the hold to the daemon when it changed.
    fn flush_holders(&mut self);
}

impl PanelHoldState for State {
    fn bind_holder(&mut self, client: &wayland_server::Client, obj: WmPanelV1) {
        let daemon = client
            .get_data::<crate::capture::policy::Origin>()
            .is_some_and(|origin| {
                origin.is_notifications(self.session.programs.notifications_pid())
            });

        if daemon {
            self.add_holder(obj);
        }
    }

    fn send_focused_output(&self, obj: &WmPanelV1) {
        if obj.version() >= FOCUS_VERSION
            && let Some(output) = self.outputs.get(self.model.focused_monitor())
        {
            obj.focused_output(output.name.clone());
        }
    }

    fn focused_output_unannounced(&self) -> bool {
        self.outputs
            .get(self.model.focused_monitor())
            .is_some_and(|output| self.panel.holders.focused != output.id)
    }

    fn announce_focused_output(&mut self) {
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

    fn flush_holders(&mut self) {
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

trait PanelHoldStateLocal {
    fn add_holder(&mut self, obj: WmPanelV1);
}

impl PanelHoldStateLocal for State {
    fn add_holder(&mut self, obj: WmPanelV1) {
        if obj.version() >= HOLD_VERSION {
            obj.notification_hold(self.notification_hold().into());

            self.send_focused_output(&obj);
            self.panel.holders.objects.push(obj);
        }
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
