//! Usable area: each output's rectangle minus space reserved by layer surfaces.

use super::Desktop;
use crate::floating::bounded;
use crate::layout::Rect;

impl Desktop {
    /// Usable area of the focused monitor.
    pub fn usable_area(&self) -> Rect {
        self.monitors[self.focused].area
    }

    /// Usable area of `monitor`; the focused monitor's when out of range.
    pub fn monitor_area(&self, monitor: usize) -> Rect {
        self.monitors
            .get(monitor)
            .unwrap_or(&self.monitors[self.focused])
            .area
    }

    /// Sets a monitor's usable area and fits its shown workspace to it, plus
    /// every hidden workspace last tiled for the monitor's old area.
    pub fn set_monitor_area(&mut self, monitor: usize, area: Rect) {
        let Some(shown) = self.monitors.get_mut(monitor) else {
            return;
        };

        let old = shown.area;
        shown.area = area;

        for workspace in 0..self.spaces.len() {
            let hidden_here = self.spaces[workspace].area == old && !self.shown(workspace);

            if workspace == self.monitors[monitor].workspace || hidden_here {
                self.fit(workspace, area);
            }
        }
    }

    /// Retiles a workspace for a new usable area and moves floating windows,
    /// including saved floating rectangles, along with it.
    pub(super) fn fit(&mut self, workspace: usize, area: Rect) {
        let space = &mut self.spaces[workspace];

        if area == space.area {
            return;
        }

        let old = space.area;
        space.area = area;

        for window in &mut space.windows {
            if window.floating {
                window.rect = relocate(window.rect, old, area);
            }

            if let Some(saved) = &mut window.saved {
                *saved = relocate(*saved, old, area);
            }
        }

        self.retile(workspace);
    }
}

// Keep fully visible floating windows inside the new work area where they fit.
// Preserve deliberate off-screen placement relative to the old usable origin.
pub(super) fn relocate(rect: Rect, old: Rect, area: Rect) -> Rect {
    let mut moved = rect;
    moved.x += area.x - old.x;
    moved.y += area.y - old.y;

    if rect.clip(old) == rect {
        moved.x = moved.x.min(area.x + (area.w - rect.w).max(0));
        moved.y = moved.y.min(area.y + (area.h - rect.h).max(0));
    }

    bounded(moved, area)
}
