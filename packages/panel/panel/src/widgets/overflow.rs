//! Dock overflow on short outputs: tiles that would reach the status group are hidden
//! from the end, so every visible control keeps its design size.

use super::{FIRST_DOCK_WIDGET, Kind, Rail};

/// Top of the first dock tile, the tile pitch and the launcher height (design px).
pub(super) const DOCK_TOP: i32 = 227;
pub(super) const TILE_PITCH: i32 = 52;
pub(super) const LAUNCHER_HEIGHT: i32 = 32;
/// Space kept between the launcher and the control below it.
const GAP: i32 = 8;

impl Rail {
    /// Hides the dock tiles that do not fit above the status group (and the LIVE chip),
    /// moving the launcher below the last shown tile. True when anything changed.
    pub fn fit_dock(&mut self) -> bool {
        let limit = self.dock_limit();
        let tiles = self.widgets[FIRST_DOCK_WIDGET..]
            .iter()
            .take_while(|widget| matches!(widget.kind, Kind::Dock(..)))
            .count();
        // `shown` tiles fit when the launcher below them ends above the limit.
        let room = limit - DOCK_TOP - LAUNCHER_HEIGHT;
        let shown = (room.max(0) / TILE_PITCH).min(tiles as i32) as usize;
        let launcher = FIRST_DOCK_WIDGET + tiles;
        let launcher_top = DOCK_TOP + shown as i32 * TILE_PITCH;
        let mut changed = false;

        for index in FIRST_DOCK_WIDGET..launcher {
            changed |= self.set_overflow(index, index - FIRST_DOCK_WIDGET >= shown);
        }

        let widget = &mut self.widgets[launcher];
        changed |= widget.rect.y != launcher_top;
        widget.rect.y = launcher_top;
        changed |= self.set_overflow(launcher, launcher_top + LAUNCHER_HEIGHT > limit);

        changed
    }

    /// The lowest y the dock may reach: above the LIVE chip when shown, else the status group.
    fn dock_limit(&self) -> i32 {
        let live = self.widgets.iter().find_map(|widget| match widget.kind {
            Kind::Live(count) if count > 0 => Some(widget.rect.y),
            _ => None,
        });

        live.unwrap_or(self.status.y) - GAP
    }

    fn set_overflow(&mut self, index: usize, overflow: bool) -> bool {
        let widget = &mut self.widgets[index];
        let changed = widget.overflow != overflow;
        widget.overflow = overflow;

        if changed && overflow {
            self.pointer.forget(index);
            self.focus.forget(index);
        }

        changed
    }
}
