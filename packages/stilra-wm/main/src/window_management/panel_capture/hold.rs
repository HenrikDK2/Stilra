//! Rearranges mapped notifications when a capture changes the notification hold.

use crate::state::State;
use crate::state::contracts::ArrangeRequestState as _;
use crate::window_management::panel_capture::PanelCaptureLive as _;

pub(crate) trait PanelCaptureHold {
    /// A stream or direct session ended.
    fn panel_capture_ended(&mut self, session: u32);

    /// Rearrange if the hold differs from `was_held` and a notification is mapped.
    fn update_notification_hold(&mut self, was_held: bool);
}

impl PanelCaptureHold for State {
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
            self.request_arrange();
        }
    }
}
