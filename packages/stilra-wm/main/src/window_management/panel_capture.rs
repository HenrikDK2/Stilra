//! Live captures as the panel lists them, and the notification hold they raise.
//! Capture and the panel handlers both report here, below either of them.

use crate::state::State;
use crate::window_management::arrange::ArrangeState as _;
use crate::window_management::layers::LayersSurface as _;

pub(crate) trait PanelCaptureLive {
    /// Notifications are hidden: locked, or a capture runs and the setting asks for it.
    fn notification_hold(&self) -> bool;

    fn panel_capture_changed(&mut self);

    /// A stream or direct session ended.
    fn panel_capture_ended(&mut self, session: u32);

    /// Rearrange if the hold differs from `was_held` and a notification is mapped.
    fn update_notification_hold(&mut self, was_held: bool);
}

impl PanelCaptureLive for State {
    fn notification_hold(&self) -> bool {
        self.session.lock.locked()
            || (self.consent.share.settings.hide_notifications
                && !self.panel.live.started.is_empty())
    }

    fn panel_capture_changed(&mut self) {
        self.panel.live.changed = true;
        self.panel.dirty = true;
    }

    fn panel_capture_ended(&mut self, session: u32) {
        let was_held = self.notification_hold();
        let live = &mut self.panel.live;
        live.started.retain(|(id, _)| *id != session);
        live.named.retain(|named| named.session != session);
        live.viewers.retain(|viewer| viewer.session != session);
        self.panel_capture_changed();
        self.update_notification_hold(was_held);
    }

    fn update_notification_hold(&mut self, was_held: bool) {
        if self.notification_hold() != was_held
            && self
                .surfaces
                .iter()
                .any(|surface| surface.is_notification())
        {
            self.arrange();
        }
    }
}
