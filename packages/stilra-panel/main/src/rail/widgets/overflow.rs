//! Overflow on short outputs: tiles and pills that would reach the status group are hidden
//! from the end, so every visible control keeps its design size.

use super::{Kind, Rail};

/// Distance between the tops of two app tiles, and the tile height (design px).
pub(crate) const TILE_PITCH: i32 = 48;
pub(crate) const TILE_HEIGHT: i32 = 44;
/// Space kept between the last tile and the control below it.
const GAP: i32 = 8;

impl Rail {
    /// Hides the tiles and workspace pills that do not fit above the status group (and the LIVE chip).
    /// True when anything changed.
    pub fn fit_dock(&mut self) -> bool {
        let room = self.dock_limit() - self.dock_top;

        let fit = if room < TILE_HEIGHT {
            0
        } else {
            ((room - TILE_HEIGHT) / TILE_PITCH + 1) as usize
        };
        let start = self.dock_start();
        let limit = self.dock_limit();
        let mut changed = false;
        for index in 0..start {
            changed |= self.set_overflow(index, self.widgets[index].rect.bottom() > limit);
        }

        if !self.plan.apps.is_empty() {
            let height = i32::from(self.separator.y < limit);
            changed |= self.separator.height != height;
            self.separator.height = height;
        }

        for tile in 0..self.plan.apps.len() {
            changed |= self.set_overflow(start + tile, tile >= fit);
        }

        changed
    }

    /// The lowest y the apps may reach: above the LIVE chip when shown, else the status group.
    pub(crate) fn dock_limit(&self) -> i32 {
        let widget = &self.widgets[self.live_index()];
        let limit = match widget.kind {
            Kind::Live(count) if count > 0 => widget.rect.y,
            _ => self.tray_top,
        };

        limit - GAP
    }

    fn set_overflow(&mut self, index: usize, overflow: bool) -> bool {
        let widget = &mut self.widgets[index];
        let changed = widget.overflow != overflow;
        widget.overflow = overflow;

        if changed && overflow {
            self.forget_pointer(index);
            self.focus.forget(index);
        }

        changed
    }
}
