//! The LIVE chip as a rail widget: Screen sync (Rail methods live in `panel-rail-tray`).

use crate::{Screen, popup::Detail};
use panel_dashboard_ui::live::Capture;

impl Screen {
    /// Applies the session count and marks the open Sharing popover for repaint
    /// after a capture change.
    pub fn sync_live(&mut self, live: &Capture) {
        self.update_live(live.count());

        if live.changed
            && let Some(popup) = &mut self.popup
            && popup.detail == Detail::Live
        {
            popup.dirty = true;
        }
    }

    /// Applies the session count: chip, and the popover closing when none is left.
    fn update_live(&mut self, count: u16) {
        self.live_count = count;

        if count == 0 && self.detail == Some(Detail::Live) {
            self.detail = None;
        }

        self.apply_live();
    }

    /// Pushes the stored count and open state into the rail; a rebuilt rail starts empty.
    pub fn apply_live(&mut self) {
        let open = self.detail == Some(Detail::Live);
        let count = self.live_count;

        if let Some(rail) = &mut self.rail
            && rail.set_live(count, open)
        {
            self.dirty[0] = true;
        }
    }
}
