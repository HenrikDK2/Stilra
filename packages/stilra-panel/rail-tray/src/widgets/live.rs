//! The LIVE chip as a rail widget: a rose tile above the status group.

use super::{Kind, Rail};
use stilra_ui::Rect;

const WIDTH: i32 = 54;
const HEIGHT: i32 = 44;
const GAP: i32 = 8;

impl Rail {
    /// Rail::new reserves one LIVE slot immediately after the tray, even when hidden.
    #[inline]
    pub fn live_index(&self) -> usize {
        self.tray_start() + crate::tray::SLOTS
    }

    /// Moves the chip above the status group. True when a visible chip moved.
    pub fn reposition_live(&mut self) -> bool {
        let index = self.live_index();

        let rect = Rect::new(9, self.tray_top - GAP - HEIGHT, WIDTH, HEIGHT);
        let widget = &mut self.widgets[index];
        let moved = widget.rect != rect;
        widget.rect = rect;

        moved && matches!(widget.kind, Kind::Live(count) if count > 0)
    }

    /// Shows `count` sessions (0 hides the chip). True when painting must change.
    pub fn set_live(&mut self, count: u16, open: bool) -> bool {
        let index = self.live_index();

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
            self.forget_pointer(index);
            self.focus.forget(index);
        }

        // The chip takes dock space on short outputs; its own repaint covers the rail.
        self.fit_dock();

        true
    }
}
