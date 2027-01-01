//! Usable area: each output's rectangle minus space reserved by layer surfaces.

use super::{Desktop, Monitor};
use crate::floating::bounded;
use crate::layout::Rect;

impl Desktop {
    pub fn workspace_area(&self, workspace: usize) -> Rect {
        self.spaces[workspace].area
    }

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
        let shown = *shown;

        for workspace in 0..self.spaces.len() {
            let hidden_here = self.spaces[workspace].area == old && !self.shown(workspace);

            if workspace == shown.workspace || hidden_here {
                self.fit(workspace, shown);
            }
        }
    }

    /// Retiles a workspace for a new usable area and moves floating windows,
    /// including saved floating rectangles, along with it.
    pub(super) fn fit(&mut self, workspace: usize, monitor: Monitor) {
        let space = &mut self.spaces[workspace];
        let layout = space.layout;

        if space.aspect != monitor.aspect {
            space.aspect = monitor.aspect;

            if !space.layout_selected && super::tiling::has_aspect_default(&self.layouts) {
                space.use_default_layout(&self.layouts);
            }
        }

        if layout != space.layout {
            space.reset_zones();
        }

        let area = monitor.area;
        let old = space.area;

        if old != area {
            space.area = area;
            space.relocate_windows(old, area);
        }

        let scale_changed = workspace == monitor.workspace && space.gap_scale != monitor.gap_scale;

        if old != area || layout != space.layout || scale_changed {
            self.retile(workspace);
        }
    }
}

impl super::Workspace {
    fn relocate_windows(&mut self, old: Rect, area: Rect) {
        for window in self
            .windows
            .iter_mut()
            .chain(self.minimized.iter_mut().map(|(_, window)| window))
        {
            window.relocate(old, area);
        }
    }
}

impl super::Window {
    /// Keep a tiled window's saved floating position relative to its new output too.
    pub(super) fn relocate(&mut self, old: Rect, area: Rect) {
        if self.floating {
            self.rect = relocate(self.rect, old, area);
        }

        if let Some(saved) = &mut self.saved {
            *saved = relocate(*saved, old, area);
        }
    }
}

// Keep fully visible floating windows inside the new work area where they fit.
// Preserve deliberate off-screen placement relative to the old usable origin.
fn relocate(rect: Rect, old: Rect, area: Rect) -> Rect {
    let mut moved = rect;
    moved.x += area.x - old.x;
    moved.y += area.y - old.y;

    if rect.clip(old) == rect {
        moved.x = moved.x.min(area.x + (area.w - rect.w).max(0));
        moved.y = moved.y.min(area.y + (area.h - rect.h).max(0));
    }

    bounded(moved, area)
}
