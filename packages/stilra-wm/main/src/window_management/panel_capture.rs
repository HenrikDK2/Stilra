//! Live captures as the panel lists them, and the notification hold they raise.
//! Capture and the panel handlers both report here, below either of them.

use crate::state::State;

pub(crate) mod hold;

pub(crate) trait PanelCaptureLive {
    /// Notifications are hidden: locked, or a capture runs and the setting asks for it.
    fn notification_hold(&self) -> bool;

    fn panel_capture_changed(&mut self);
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
}
