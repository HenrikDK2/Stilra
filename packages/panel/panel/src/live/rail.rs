//! The LIVE chip as a rail widget: a rose tile above the status group.

use stilra_ui::Rect;

use crate::{
    Screen,
    popup::Detail,
    widgets::{Kind, Rail},
};

const WIDTH: i32 = 54;
const HEIGHT: i32 = 44;
const GAP: i32 = 8;

impl Rail {
    fn live_index(&self) -> Option<usize> {
        self.widgets
            .iter()
            .position(|widget| matches!(widget.kind, Kind::Live(_)))
    }

    /// Moves the chip above the status group. True when a visible chip moved.
    pub fn reposition_live(&mut self) -> bool {
        let Some(index) = self.live_index() else {
            return false;
        };

        let rect = Rect::new(9, self.status.y - GAP - HEIGHT, WIDTH, HEIGHT);
        let widget = &mut self.widgets[index];
        let moved = widget.rect != rect;
        widget.rect = rect;

        moved && matches!(widget.kind, Kind::Live(count) if count > 0)
    }

    /// Shows `count` sessions (0 hides the chip). True when painting must change.
    pub fn set_live(&mut self, count: u16, open: bool) -> bool {
        let Some(index) = self.live_index() else {
            return false;
        };

        let moved = self.reposition_live();

        let old = match self.widgets[index].kind {
            Kind::Live(old) => old,
            _ => 0,
        };

        if old == count && self.live_open == open && !moved {
            return false;
        }

        self.widgets[index].kind = Kind::Live(count);
        self.live_open = open;

        if count == 0 {
            self.pointer.forget(index);
            self.focus.forget(index);
        }

        // The chip takes dock space on short outputs; its own repaint covers the rail.
        self.fit_dock();

        true
    }
}

impl Screen {
    /// Applies the session count and marks the open Sharing popover for repaint
    /// after a capture change.
    pub fn sync_live(&mut self, live: &super::Capture) {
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
